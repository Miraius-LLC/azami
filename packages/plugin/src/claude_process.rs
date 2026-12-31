//! Local Claude process and registration evidence shared by native hosts.

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod qualification;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub use qualification::{
    ForegroundProcess, ObservedConversation, RegisteredConversation, connect_claude_peer,
    qualify_foreground,
};

use std::path::{Path, PathBuf};

use crate::worker::NativeRouteRejection;

#[cfg(any(target_os = "linux", target_os = "macos"))]
/// Resolve the configuration directory from a live Claude process.
pub fn claude_process_config(pid: u32) -> Option<PathBuf> {
    claude_process_environment(pid, |entries| claude_config_from_environment(entries))?
}

/// Recover a configuration only for a process in this Worker's home.
pub fn claude_process_config_in_home(pid: u32, home: &Path) -> Option<PathBuf> {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt as _};

    claude_process_environment(pid, |entries| {
        let entries: Vec<_> = entries.collect();
        let matching = entries
            .iter()
            .filter_map(|entry| entry.strip_prefix(b"HOME="))
            .any(|value| {
                let candidate = Path::new(OsStr::from_bytes(value));
                candidate == home
                    || (candidate.is_absolute()
                        && candidate.canonicalize().ok().as_deref() == Some(home))
            });
        if matching {
            claude_config_from_environment(entries)
        } else {
            None
        }
    })?
}

#[cfg(target_os = "linux")]
/// Read a process environment for local provider identification.
pub fn claude_process_environment<T>(
    pid: u32,
    read: impl FnOnce(&mut dyn Iterator<Item = &[u8]>) -> T,
) -> Option<T> {
    use std::io::Read as _;

    const MAX_ENV_BYTES: u64 = 1024 * 1024;
    let mut bytes = Vec::new();
    std::fs::File::open(format!("/proc/{pid}/environ"))
        .ok()?
        .take(MAX_ENV_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX_ENV_BYTES || bytes.last() != Some(&0) {
        return None;
    }
    Some(read(&mut bytes[..bytes.len() - 1].split(|byte| *byte == 0)))
}

#[cfg(target_os = "macos")]
/// Read a process environment for local provider identification.
pub fn claude_process_environment<T>(
    pid: u32,
    read: impl FnOnce(&mut dyn Iterator<Item = &[u8]>) -> T,
) -> Option<T> {
    use std::os::unix::ffi::OsStrExt as _;

    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

    let pid = Pid::from_u32(pid);
    let mut system = System::new().ok()?;
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[pid]),
        true,
        ProcessRefreshKind::nothing().with_environ(UpdateKind::Always),
    );
    let process = system.process(pid)?;
    Some(read(
        &mut process.environ().iter().map(|entry| entry.as_bytes()),
    ))
}

#[cfg(target_os = "linux")]
/// Read a process birth stamp and parent PID for the given UID.
pub fn process_stamp(pid: u32, uid: u32) -> Option<(std::num::NonZeroU64, u32)> {
    use std::os::unix::fs::MetadataExt as _;

    let dir = PathBuf::from(format!("/proc/{pid}"));
    if std::fs::metadata(&dir).ok()?.uid() != uid {
        return None;
    }
    let stat = std::fs::read_to_string(dir.join("stat")).ok()?;
    let mut fields = stat.rsplit_once(") ")?.1.split_whitespace();
    let parent = fields.nth(1)?.parse().ok()?;
    let generation = fields.nth(17)?.parse().ok()?;
    Some((generation, parent))
}

#[cfg(target_os = "macos")]
/// Read a process birth stamp and parent PID for the given UID.
pub fn process_stamp(pid: u32, uid: u32) -> Option<(std::num::NonZeroU64, u32)> {
    use proc_pidinfo::{Pid, ProcBSDInfo, proc_pidinfo};

    i32::try_from(pid).ok()?;
    let info = proc_pidinfo::<ProcBSDInfo>(Pid(pid)).ok()??;
    if info.pbi_pid.0 != pid || info.pbi_uid != uid {
        return None;
    }
    Some((macos_process_generation(&info)?, info.pbi_ppid.0))
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
/// Resolve the Claude configuration root from its inherited environment.
pub fn claude_config_from_environment<'a>(
    entries: impl IntoIterator<Item = &'a [u8]>,
) -> Option<PathBuf> {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt as _;

    let mut config = None;
    let mut home = None;
    for entry in entries {
        let (slot, value) = if let Some(value) = entry.strip_prefix(b"CLAUDE_CONFIG_DIR=") {
            (&mut config, value)
        } else if let Some(value) = entry.strip_prefix(b"HOME=") {
            (&mut home, value)
        } else {
            continue;
        };
        if slot.replace(Path::new(OsStr::from_bytes(value))).is_some() {
            return None;
        }
    }
    if let Some(config) = config.filter(|path| !path.is_empty()) {
        return config.is_absolute().then(|| config.to_path_buf());
    }
    home.filter(|path| path.is_absolute())
        .map(|path| path.join(".claude"))
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[derive(Clone, Debug, Eq, PartialEq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
/// The session and peer endpoint recorded by the Claude process.
pub struct ClaudeRegistration {
    pid: u32,
    pub session_id: String,
    pub messaging_socket_path: Option<PathBuf>,
    pub version: Option<String>,
}

/// A locally observed conversation bound to a specific process lifetime.
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProcessConversation {
    pub pid: u32,
    pub generation: std::num::NonZeroU64,
    pub session_id: String,
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
impl ProcessConversation {
    /// Recheck the process lifetime and its own registration together.
    pub fn still_registered(&self, config: &Path, uid: u32) -> bool {
        let still_alive =
            || process_stamp(self.pid, uid).map(|stamp| stamp.0) == Some(self.generation);
        still_alive()
            && read_claude_registration(config, self.pid, uid)
                .is_ok_and(|(record, _)| record.session_id == self.session_id)
            && still_alive()
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
impl ClaudeRegistration {
    /// Bind the registration to the generation observed for its owning PID.
    pub fn conversation(&self, generation: std::num::NonZeroU64) -> ProcessConversation {
        ProcessConversation {
            pid: self.pid,
            generation,
            session_id: self.session_id.clone(),
        }
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
/// Read the registration belonging to a local Claude process.
pub fn read_claude_registration(
    config: &Path,
    pid: u32,
    uid: u32,
) -> Result<(ClaudeRegistration, std::time::SystemTime), NativeRouteRejection> {
    use rustix::fs::{Mode, OFlags, open, openat};
    use std::fs::File;
    use std::io::Read as _;
    use std::os::unix::fs::MetadataExt as _;

    const MAX_RECORD_BYTES: u64 = 16 * 1024;
    let unavailable = NativeRouteRejection::ObservationUnavailable;
    let sessions = File::from(
        open(
            config.join("sessions"),
            OFlags::RDONLY | OFlags::CLOEXEC | OFlags::DIRECTORY | OFlags::NOFOLLOW,
            Mode::empty(),
        )
        .map_err(|_| unavailable)?,
    );
    let directory = sessions.metadata().map_err(|_| unavailable)?;
    let record = File::from(
        openat(
            &sessions,
            format!("{pid}.json"),
            OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK,
            Mode::empty(),
        )
        .map_err(|_| unavailable)?,
    );
    let metadata = record.metadata().map_err(|_| unavailable)?;
    let private_directory = directory.uid() == uid && directory.mode() & 0o077 == 0;
    if !metadata.is_file()
        || metadata.uid() != uid
        || (metadata.mode() & 0o022 != 0 && !private_directory)
    {
        return Err(unavailable);
    }
    let mut bytes = Vec::new();
    record
        .take(MAX_RECORD_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| unavailable)?;
    if bytes.len() as u64 > MAX_RECORD_BYTES {
        return Err(unavailable);
    }
    let registration: ClaudeRegistration =
        serde_json::from_slice(&bytes).map_err(|_| unavailable)?;
    if registration.pid != pid || registration.session_id.is_empty() {
        return Err(unavailable);
    }
    Ok((registration, metadata.modified().map_err(|_| unavailable)?))
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
/// Confirm the socket path, owner and file identity recorded by Claude.
pub fn verify_registered_socket(
    registration: &ClaudeRegistration,
    modified: std::time::SystemTime,
    socket: &Path,
    uid: u32,
) -> Result<(u64, u64), NativeRouteRejection> {
    use std::{
        fs,
        os::unix::fs::{FileTypeExt as _, MetadataExt as _},
    };

    let unavailable = NativeRouteRejection::ObservationUnavailable;
    let registered = registration
        .messaging_socket_path
        .as_ref()
        .ok_or(unavailable)?;
    let metadata = fs::symlink_metadata(socket).map_err(|_| unavailable)?;
    if !registered.is_absolute()
        || !metadata.file_type().is_socket()
        || metadata.uid() != uid
        || modified < metadata.modified().map_err(|_| unavailable)?
        || fs::canonicalize(registered).map_err(|_| unavailable)?
            != fs::canonicalize(socket).map_err(|_| unavailable)?
    {
        return Err(unavailable);
    }
    Ok((metadata.dev(), metadata.ino()))
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
/// Verify that the kernel identifies the stream peer as the given Claude process.
pub fn verify_claude_peer(
    stream: &tokio::net::UnixStream,
    pid: u32,
    uid: u32,
) -> Result<(), NativeRouteRejection> {
    use NativeRouteRejection as Rejection;
    let unavailable = Rejection::PeerIdentityUnavailable;
    #[cfg(target_os = "macos")]
    let (peer_uid, peer_pid) = {
        use nix::sys::socket::{getsockopt, sockopt::LocalPeerPid};
        let (uid, _) = nix::unistd::getpeereid(stream).map_err(|_| unavailable)?;
        (
            uid.as_raw(),
            getsockopt(stream, LocalPeerPid).map_err(|_| unavailable)?,
        )
    };
    #[cfg(target_os = "linux")]
    let (peer_uid, peer_pid) = {
        let peer = stream.peer_cred().map_err(|_| unavailable)?;
        (peer.uid(), peer.pid().ok_or(unavailable)?)
    };
    if peer_uid != uid {
        return Err(Rejection::PeerUidMismatch);
    }
    if u32::try_from(peer_pid).ok() != Some(pid) {
        return Err(Rejection::PeerPidMismatch);
    }
    Ok(())
}

#[cfg(target_os = "linux")]
/// Read the arguments of a live local process.
pub fn process_arguments(pid: u32) -> Option<Vec<std::ffi::OsString>> {
    use std::io::Read as _;
    use std::os::unix::ffi::OsStringExt as _;

    let mut bytes = Vec::new();
    let bound = 1024 * 1024;
    std::fs::File::open(format!("/proc/{pid}/cmdline"))
        .ok()?
        .take(bound + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > bound || bytes.pop() != Some(0) {
        return None;
    }
    Some(
        bytes
            .split(|byte| *byte == 0)
            .map(|arg| std::ffi::OsString::from_vec(arg.to_vec()))
            .collect(),
    )
}

#[cfg(target_os = "macos")]
/// Read the arguments of a live local process.
pub fn process_arguments(pid: u32) -> Option<Vec<std::ffi::OsString>> {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

    let pid = Pid::from_u32(pid);
    let mut system = System::new().ok()?;
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[pid]),
        true,
        ProcessRefreshKind::nothing().with_cmd(UpdateKind::Always),
    );
    Some(system.process(pid)?.cmd().to_vec())
}

#[cfg(target_os = "linux")]
/// Read the parent PID of a local process.
pub fn parent_process(pid: u32) -> Option<u32> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    stat.rsplit_once(") ")?
        .1
        .split_whitespace()
        .nth(1)?
        .parse()
        .ok()
}

#[cfg(target_os = "macos")]
/// Read the parent PID of a local process.
pub fn parent_process(pid: u32) -> Option<u32> {
    use proc_pidinfo::{Pid, ProcBSDInfo, proc_pidinfo};
    Some(proc_pidinfo::<ProcBSDInfo>(Pid(pid)).ok()??.pbi_ppid.0)
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[derive(Debug, PartialEq, Eq)]
/// Local evidence about the process that sent a receipt hook.
pub enum ReceiptHookCaller {
    Claude(bool),
    Codex,
    Unknown,
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
/// Prefer the installed Codex invocation, then the nearest recognized agent.
pub fn receipt_hook_caller(peer: u32, id: &str) -> ReceiptHookCaller {
    let peer_args = process_arguments(peer).unwrap_or_default();
    if let [.., command, socket_flag, socket, home_flag, home] = peer_args.as_slice()
        && command == "hook-receipt"
        && socket_flag == "--worker-socket"
        && home_flag == "--codex-home"
        && Path::new(socket).is_absolute()
        && Path::new(home).is_absolute()
    {
        return ReceiptHookCaller::Codex;
    }
    let Some(uid) = worker_effective_uid() else {
        return ReceiptHookCaller::Unknown;
    };
    let mut pid = peer;
    for _ in 0..8 {
        if pid <= 1 {
            break;
        }
        if let Some(config) = claude_process_config(pid)
            && let Ok((registration, _)) = read_claude_registration(&config, pid, uid)
        {
            return ReceiptHookCaller::Claude(registration.session_id == id);
        }
        let args = if pid == peer {
            peer_args.first().cloned()
        } else {
            process_arguments(pid).and_then(|args| args.into_iter().next())
        };
        match args.as_deref().and_then(|arg| Path::new(arg).file_name()) {
            // An unregistered Claude still bounds the ancestry of its own hook.
            Some(name) if name == "claude" => break,
            Some(name) if name == "codex" => return ReceiptHookCaller::Codex,
            _ => {}
        }
        let Some(parent) = parent_process(pid) else {
            break;
        };
        pid = parent;
    }
    ReceiptHookCaller::Unknown
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
/// Whether a process is an agent that verifies its own seat from its ancestry.
pub fn is_native_agent(pid: u32, uid: u32, arguments: &[std::ffi::OsString]) -> bool {
    let name = arguments
        .first()
        .and_then(|argument| Path::new(argument).file_name());
    name.is_some_and(|name| name == "claude" || name == "codex")
        || claude_process_config(pid)
            .is_some_and(|config| read_claude_registration(&config, pid, uid).is_ok())
}

#[cfg(target_os = "macos")]
/// Read the effective UID of this Worker process.
pub fn worker_effective_uid() -> Option<u32> {
    use proc_pidinfo::{ProcBSDInfo, proc_pidinfo_self};

    let info = proc_pidinfo_self::<ProcBSDInfo>().ok()??;
    (info.pbi_pid.0 == std::process::id()).then_some(info.pbi_uid)
}

#[cfg(target_os = "linux")]
/// Read the effective UID of this Worker process.
pub fn worker_effective_uid() -> Option<u32> {
    use std::os::unix::fs::MetadataExt as _;
    Some(std::fs::metadata("/proc/self").ok()?.uid())
}

#[cfg(target_os = "macos")]
/// Read the birth stamp returned by the macOS process API.
pub fn macos_process_generation(info: &proc_pidinfo::ProcBSDInfo) -> Option<std::num::NonZeroU64> {
    if info.pbi_start_tvusec >= 1_000_000 {
        return None;
    }
    info.pbi_start_tvsec
        .checked_mul(1_000_000)
        .and_then(|seconds| seconds.checked_add(info.pbi_start_tvusec))
        .and_then(std::num::NonZeroU64::new)
}

/// A PID list read on demand within one foreground observation sweep.
pub type SweepProcessIds = std::sync::Mutex<Option<Vec<u32>>>;

/// Enumerate process IDs without reading their environments.
#[cfg(target_os = "macos")]
pub fn process_ids() -> Vec<u32> {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};

    let Ok(mut system) = System::new() else {
        return Vec::new();
    };
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    system.processes().keys().map(|pid| pid.as_u32()).collect()
}

/// Enumerate process IDs without reading their environments.
#[cfg(target_os = "linux")]
pub fn process_ids() -> Vec<u32> {
    let Ok(directory) = std::fs::read_dir("/proc") else {
        return Vec::new();
    };
    directory
        .flatten()
        .filter_map(|entry| entry.file_name().to_str()?.parse().ok())
        .collect()
}
