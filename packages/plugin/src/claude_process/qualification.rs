//! Qualify a local Claude conversation from a foreground process report.

use std::{
    future::Future,
    num::NonZeroU64,
    path::{Path, PathBuf},
};
use tokio::net::UnixStream;

use super::{
    ClaudeRegistration, ProcessConversation, process_stamp, read_claude_registration,
    verify_claude_peer, verify_registered_socket, worker_effective_uid,
};
use crate::worker::NativeRouteRejection as Rejection;

/// One process reported in a terminal foreground group.
#[derive(Debug, serde::Deserialize, Eq, PartialEq)]
pub struct ForegroundProcess {
    pub name: String,
    pub pid: u32,
}

#[derive(Eq, PartialEq)]
struct Foreground {
    pid: u32,
    generation: NonZeroU64,
    socket_hint: Option<PathBuf>,
}

/// The registration and its socket, bound to an observed process lifetime.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RegisteredConversation {
    pub conversation: ProcessConversation,
    pub socket: Option<PathBuf>,
    pub version: Option<String>,
    registration: ClaudeRegistration,
    socket_file: Option<(u64, u64)>,
}

impl RegisteredConversation {
    /// Read one process registration and qualify its named socket when present.
    ///
    /// # Errors
    /// Returns the process, registration or socket rejection.
    pub fn read(
        config: &Path,
        pid: u32,
        generation: NonZeroU64,
        socket_hint: Option<&Path>,
        uid: u32,
    ) -> Result<Self, Rejection> {
        let (registration, modified) = read_claude_registration(config, pid, uid)?;
        let socket = socket_hint.map(Path::to_path_buf).or_else(|| {
            registration
                .messaging_socket_path
                .clone()
                .filter(|path| std::fs::symlink_metadata(path).is_ok())
        });
        let socket_file = socket
            .as_deref()
            .map(|path| verify_registered_socket(&registration, modified, path, uid))
            .transpose()?;
        if process_stamp(pid, uid).map(|(start, _)| start) != Some(generation) {
            return Err(Rejection::ForegroundChanged);
        }
        Ok(Self {
            conversation: registration.conversation(generation),
            socket,
            version: registration.version.clone(),
            registration,
            socket_file,
        })
    }

    /// Return the socket and its file identity when the registration supports input.
    ///
    /// # Errors
    /// Returns a rejection when the socket is absent.
    pub fn required_socket(&self) -> Result<(&Path, (u64, u64)), Rejection> {
        self.socket
            .as_deref()
            .zip(self.socket_file)
            .ok_or(Rejection::SocketMissing)
    }

    /// Recheck the registration and file identity after obtaining the peer.
    ///
    /// # Errors
    /// Returns a rejection if any fact changed.
    pub fn confirm(&self, config: &Path, uid: u32) -> Result<(), Rejection> {
        let (registration, modified) =
            read_claude_registration(config, self.conversation.pid, uid)?;
        if registration != self.registration
            || process_stamp(self.conversation.pid, uid).map(|(start, _)| start)
                != Some(self.conversation.generation)
        {
            return Err(Rejection::ForegroundChanged);
        }
        if let Some(socket) = &self.socket
            && Some(verify_registered_socket(
                &registration,
                modified,
                socket,
                uid,
            )?) != self.socket_file
        {
            return Err(Rejection::SocketChanged);
        }
        Ok(())
    }
}

/// Connect to the qualified Claude address and verify its peer. A missing
/// listener can support continuity, while input requires a connected peer.
///
/// # Errors
/// Returns a rejection for an unexpected connection error or a wrong peer.
pub async fn connect_claude_peer(
    socket: &Path,
    pid: u32,
    uid: u32,
) -> Result<Option<UnixStream>, Rejection> {
    match UnixStream::connect(socket).await {
        Ok(peer) => {
            verify_claude_peer(&peer, pid, uid)?;
            Ok(Some(peer))
        }
        Err(error)
            if matches!(
                error.kind(),
                std::io::ErrorKind::ConnectionRefused | std::io::ErrorKind::NotFound
            ) =>
        {
            Ok(None)
        }
        Err(_) => Err(Rejection::SocketConnectFailed),
    }
}

/// A target with one verified Claude foreground process and registration.
pub struct ObservedConversation {
    pub registered: RegisteredConversation,
    pub continuity_only: bool,
}

/// Resolve a current conversation. The terminal supplies only its foreground
/// observations. Registration, peer verification and continuity are decided here.
///
/// # Errors
/// Returns a rejection when the foreground or local evidence cannot be verified.
pub async fn qualify_foreground<F>(
    foreground: impl Fn() -> F,
    root: &Path,
    process_config: impl FnOnce(u32) -> Option<PathBuf> + Send + 'static,
) -> Result<ObservedConversation, Rejection>
where
    F: Future<Output = Result<Vec<ForegroundProcess>, Rejection>>,
{
    let uid = worker_effective_uid().ok_or(Rejection::WorkerIdentityUnavailable)?;
    let observed = select_foreground(foreground().await?, root, uid)?;
    let pid = observed.pid;
    let generation = observed.generation;
    let socket_hint = observed.socket_hint.clone();
    let (config, registered) = tokio::task::spawn_blocking(move || {
        let config = process_config(pid).ok_or(Rejection::ObservationUnavailable)?;
        let registered =
            RegisteredConversation::read(&config, pid, generation, socket_hint.as_deref(), uid)?;
        Ok::<_, Rejection>((config, registered))
    })
    .await
    .map_err(|_| Rejection::ObservationUnavailable)??;
    let peer = match &registered.socket {
        Some(path) => connect_claude_peer(path, pid, uid).await?,
        None => None,
    };
    if select_foreground(foreground().await?, root, uid)? != observed {
        return Err(Rejection::ForegroundChanged);
    }
    let registered = tokio::task::spawn_blocking(move || {
        registered.confirm(&config, uid)?;
        Ok::<_, Rejection>(registered)
    })
    .await
    .map_err(|_| Rejection::ObservationUnavailable)??;
    if let Some(peer) = &peer {
        verify_claude_peer(peer, pid, uid)?;
    }
    Ok(ObservedConversation {
        registered,
        continuity_only: peer.is_none(),
    })
}

#[cfg(target_os = "linux")]
fn claude_socket(process_id: u32) -> Option<PathBuf> {
    use std::{collections::BTreeSet, fs, os::unix::fs::FileTypeExt};

    let descriptors = fs::read_dir(format!("/proc/{process_id}/fd")).ok()?;
    let inodes: BTreeSet<_> = descriptors
        .filter_map(|entry| fs::read_link(entry.ok()?.path()).ok())
        .filter_map(|link| {
            let inode = link.to_str()?.strip_prefix("socket:[")?.strip_suffix(']')?;
            inode.parse::<u64>().ok()
        })
        .collect();
    let sockets = fs::read_to_string("/proc/net/unix").ok()?;
    let candidates: BTreeSet<_> = sockets
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let inode = fields.nth(6)?.parse().ok()?;
            let path = Path::new(fields.next()?);
            if fields.next().is_some() || !inodes.contains(&inode) || !path.is_absolute() {
                return None;
            }
            let directory = path.parent()?.file_name()?.to_str()?;
            let name = path.file_stem()?.to_str()?;
            let numeric =
                |value: &str| !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit());
            if !(directory == "cc-socks"
                || directory.strip_prefix("cc-socks-").is_some_and(numeric))
                || path.extension()?.to_str()? != "sock"
                || name.parse::<u32>().ok()? != process_id
                || !fs::symlink_metadata(path).ok()?.file_type().is_socket()
            {
                return None;
            }
            Some(path.to_path_buf())
        })
        .collect();
    if candidates.len() != 1 {
        return None;
    }
    candidates.into_iter().next()
}

#[cfg(target_os = "linux")]
fn select_foreground(
    processes: Vec<ForegroundProcess>,
    _root: &Path,
    uid: u32,
) -> Result<Foreground, Rejection> {
    use std::os::unix::fs::MetadataExt as _;
    let mut candidates = processes
        .into_iter()
        .filter(|process| process.name == "claude" && process.pid != 0);
    let pid = candidates
        .next()
        .ok_or(Rejection::ForegroundIdentityMismatch)?
        .pid;
    if candidates.next().is_some() {
        return Err(Rejection::ForegroundMultiple);
    }
    let dir = PathBuf::from(format!("/proc/{pid}"));
    if std::fs::metadata(&dir)
        .map_err(|_| Rejection::ProcessUnavailable)?
        .uid()
        != uid
    {
        return Err(Rejection::ProcessUidMismatch);
    }
    let (generation, _) = process_stamp(pid, uid).ok_or(Rejection::ProcessUnavailable)?;
    Ok(Foreground {
        pid,
        generation,
        socket_hint: claude_socket(pid),
    })
}

#[cfg(target_os = "macos")]
fn select_foreground(
    processes: Vec<ForegroundProcess>,
    root: &Path,
    uid: u32,
) -> Result<Foreground, Rejection> {
    if processes.is_empty() {
        return Err(Rejection::ForegroundEmpty);
    }
    let mut candidate = None;
    for agent in processes.into_iter().filter(|process| process.pid != 0) {
        let path = match private_macos_socket_path(root, agent.pid, uid) {
            Ok(path) => Some(path),
            Err(Rejection::SocketMissing)
                if agent.name == "claude"
                    || super::claude_process_config(agent.pid).is_some_and(|config| {
                        read_claude_registration(&config, agent.pid, uid).is_ok()
                    }) =>
            {
                None
            }
            Err(Rejection::SocketMissing) => continue,
            Err(error) => return Err(error),
        };
        if candidate.replace((agent, path)).is_some() {
            return Err(Rejection::ForegroundMultiple);
        }
    }
    let (agent, path) = candidate.ok_or(Rejection::SocketMissing)?;
    let generation = macos_process_identity(agent.pid, &agent.name, uid)?;
    Ok(Foreground {
        pid: agent.pid,
        generation,
        socket_hint: path,
    })
}

#[cfg(target_os = "macos")]
fn bsd_process_name(name: &[std::ffi::c_char; 16]) -> Option<String> {
    let bytes = name.map(|byte| byte.to_ne_bytes()[0]);
    std::ffi::CStr::from_bytes_until_nul(&bytes)
        .ok()?
        .to_str()
        .ok()
        .map(str::to_owned)
}

#[cfg(target_os = "macos")]
fn macos_process_identity(
    pid: u32,
    name: &str,
    uid: u32,
) -> Result<std::num::NonZeroU64, Rejection> {
    use proc_pidinfo::{Pid, ProcBSDInfo, proc_pidinfo};

    let unavailable = Rejection::ProcessUnavailable;
    if pid == 0 || i32::try_from(pid).is_err() {
        return Err(unavailable);
    }
    let info = proc_pidinfo::<ProcBSDInfo>(Pid(pid))
        .map_err(|_| unavailable)?
        .ok_or(unavailable)?;
    if name.is_empty()
        || info.pbi_pid.0 != pid
        || bsd_process_name(&info.pbi_comm).as_deref() != Some(name)
    {
        return Err(Rejection::ForegroundIdentityMismatch);
    }
    if info.pbi_uid != uid {
        return Err(Rejection::ProcessUidMismatch);
    }
    super::macos_process_generation(&info).ok_or(unavailable)
}

#[cfg(target_os = "macos")]
fn private_macos_socket_path(root: &Path, pid: u32, uid: u32) -> Result<PathBuf, Rejection> {
    use std::{
        fs,
        io::ErrorKind,
        os::unix::fs::{FileTypeExt, MetadataExt},
    };

    if pid == 0 {
        return Err(Rejection::ProcessUnavailable);
    }
    let metadata = |path: &Path| {
        fs::symlink_metadata(path).map_err(|err| match err.kind() {
            ErrorKind::NotFound => Rejection::SocketMissing,
            _ => Rejection::SocketMetadataUnavailable,
        })
    };
    let directory = metadata(root)?;
    if !directory.is_dir() || directory.uid() != uid || directory.mode() & 0o077 != 0 {
        return Err(Rejection::SocketPermissions);
    }
    let path = root.join(format!("{pid}.sock"));
    let entry = metadata(&path)?;
    if !entry.file_type().is_socket() || entry.uid() != uid || entry.mode() & 0o077 != 0 {
        return Err(Rejection::SocketPermissions);
    }
    Ok(path)
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[test]
    fn macos_socket_requires_private_owned_directory_and_socket() {
        use std::{
            fs,
            os::unix::{fs::PermissionsExt, net::UnixListener},
        };

        let temp = tempfile::tempdir_in("/tmp").unwrap();
        let root = temp.path().join("cc-socks");
        fs::create_dir(&root).unwrap();
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        let pid = std::process::id();
        let uid = worker_effective_uid().unwrap();
        let path = root.join(format!("{pid}.sock"));
        assert_eq!(
            private_macos_socket_path(&root, pid, uid),
            Err(Rejection::SocketMissing)
        );
        let listener = UnixListener::bind(&path).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(private_macos_socket_path(&root, pid, uid), Ok(path.clone()));
        assert_eq!(
            private_macos_socket_path(&root, pid, uid ^ 1),
            Err(Rejection::SocketPermissions)
        );
        assert_eq!(
            private_macos_socket_path(&root, 0, uid),
            Err(Rejection::ProcessUnavailable)
        );
        fs::set_permissions(&root, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(
            private_macos_socket_path(&root, pid, uid),
            Err(Rejection::SocketPermissions)
        );
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        drop(listener);
        fs::remove_file(&path).unwrap();
        let decoy = temp.path().join("decoy.sock");
        let _decoy = UnixListener::bind(&decoy).unwrap();
        std::os::unix::fs::symlink(&decoy, &path).unwrap();
        assert_eq!(
            private_macos_socket_path(&root, pid, uid),
            Err(Rejection::SocketPermissions)
        );
    }

    #[test]
    fn macos_generation_comes_from_the_named_process_owned_by_the_worker() {
        use proc_pidinfo::{ProcBSDInfo, proc_pidinfo_self};

        let info = proc_pidinfo_self::<ProcBSDInfo>().unwrap().unwrap();
        let pid = std::process::id();
        let name = bsd_process_name(&info.pbi_comm).unwrap();
        let generation = macos_process_identity(pid, &name, info.pbi_uid).unwrap();
        assert_eq!(
            macos_process_identity(pid, &name, info.pbi_uid),
            Ok(generation)
        );
        assert_eq!(
            macos_process_identity(pid, &name, info.pbi_uid ^ 1),
            Err(Rejection::ProcessUidMismatch)
        );
        assert_eq!(
            macos_process_identity(pid, "different-name", info.pbi_uid),
            Err(Rejection::ForegroundIdentityMismatch)
        );
        assert_eq!(
            macos_process_identity(0, &name, info.pbi_uid),
            Err(Rejection::ProcessUnavailable)
        );
    }
}
