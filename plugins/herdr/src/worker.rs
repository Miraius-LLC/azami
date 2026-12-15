use std::{
    env,
    path::{Path, PathBuf},
    sync::Arc,
    time::Instant,
};

#[cfg(target_os = "macos")]
use azami_plugin::worker::ForegroundAuxiliaryRejection;
use azami_plugin::worker::NativeSessionIdentity;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use azami_plugin::worker::{NativeRouteRejection, NativeSocket};
use azami_plugin::{
    HostFuture, HostUnavailable, NonSubmissionReason, ObservationSubscription, ProviderSettings,
    Submission, SubmissionOutcome, WorkerHost, WorkerProvider,
};

/// The bundled Worker provider for a configured local Herdr socket.
#[derive(Default)]
pub struct HerdrWorkerProvider {
    socket: Option<Arc<PathBuf>>,
    #[cfg(target_os = "macos")]
    diagnostic: Option<fn(&str)>,
}

impl HerdrWorkerProvider {
    /// Use the socket selected by the Worker for its local Herdr session.
    pub fn new(socket: PathBuf) -> Self {
        Self {
            socket: Some(Arc::new(socket)),
            #[cfg(target_os = "macos")]
            diagnostic: None,
        }
    }
    /// Route foreground identity diagnostics to the Worker's output queue.
    #[cfg(target_os = "macos")]
    pub fn with_diagnostic_sink(mut self, sink: fn(&str)) -> Self {
        self.diagnostic = Some(sink);
        self
    }
    /// Open a host with the same socket selection as Worker activation.
    ///
    /// # Errors
    /// Returns an error if no local socket path can be resolved.
    pub fn host(&self, socket: Option<&Path>) -> Result<HerdrWorkerHost, HostUnavailable> {
        let socket = socket
            .map(|path| Arc::new(path.to_owned()))
            .or_else(|| self.socket.clone())
            .or_else(|| {
                let explicit = env::var_os("HERDR_SOCKET_PATH");
                let xdg = env::var_os("XDG_CONFIG_HOME");
                let home = env::var_os("HOME");
                herdr_socket_path(
                    explicit.as_deref().map(Path::new),
                    xdg.as_deref().map(Path::new),
                    home.as_deref().map(Path::new),
                )
                .map(Arc::new)
            })
            .ok_or(HostUnavailable)?;
        Ok(HerdrWorkerHost {
            socket,
            #[cfg(target_os = "macos")]
            diagnostic: self.diagnostic.unwrap_or(default_diagnostic),
        })
    }
}

impl WorkerProvider for HerdrWorkerProvider {
    fn activate(&self, settings: ProviderSettings) -> Result<Box<dyn WorkerHost>, HostUnavailable> {
        Ok(Box::new(self.host(settings.socket_path())?))
    }
}

fn herdr_socket_path(
    explicit: Option<&Path>,
    xdg: Option<&Path>,
    home: Option<&Path>,
) -> Option<PathBuf> {
    explicit
        .filter(|path| !path.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .or_else(|| {
            xdg.filter(|path| path.is_absolute())
                .map(Path::to_path_buf)
                .or_else(|| {
                    home.filter(|path| path.is_absolute())
                        .map(|path| path.join(".config"))
                })
                .map(|base| base.join("herdr/herdr.sock"))
        })
}

/// A local Herdr host with a fixed socket path.
pub struct HerdrWorkerHost {
    socket: Arc<PathBuf>,
    #[cfg(target_os = "macos")]
    diagnostic: fn(&str),
}

impl HerdrWorkerHost {
    /// Offer a setup prompt using this host's captured socket.
    ///
    /// # Errors
    /// Returns an error if the session changed or Herdr acceptance is unconfirmed.
    pub async fn prompt_opening_pane(
        &self,
        pane: &str,
        session: &str,
        text: &str,
    ) -> Result<(), HostUnavailable> {
        crate::observation::prompt_opening_pane(&self.socket, pane, session, text).await
    }
}

impl WorkerHost for HerdrWorkerHost {
    fn observe(&self) -> HostFuture<'_, Result<ObservationSubscription, HostUnavailable>> {
        Box::pin(crate::observation::observe(Arc::clone(&self.socket)))
    }

    fn native_sessions(
        &self,
    ) -> HostFuture<'_, Result<Vec<NativeSessionIdentity>, HostUnavailable>> {
        Box::pin(crate::observation::native_sessions(&self.socket))
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn native_socket<'a>(
        &'a self,
        target: &'a azami_plugin::TargetId,
    ) -> HostFuture<'a, Result<Option<NativeSocket>, HostUnavailable>> {
        Box::pin(async move {
            match self.native_socket_diagnostic(target).await {
                Ok(socket) => Ok(Some(socket)),
                Err(
                    NativeRouteRejection::ObservationUnavailable
                    | NativeRouteRejection::PaneMismatch,
                ) => Err(HostUnavailable),
                Err(_) => Ok(None),
            }
        })
    }

    #[cfg(target_os = "linux")]
    fn native_socket_diagnostic<'a>(
        &'a self,
        target: &'a azami_plugin::TargetId,
    ) -> HostFuture<'a, Result<NativeSocket, NativeRouteRejection>> {
        Box::pin(async move {
            use NativeRouteRejection as Rejection;

            let pid = crate::observation::foreground_claude(&self.socket, target)
                .await
                .map_err(|_| Rejection::ObservationUnavailable)?
                .ok_or(Rejection::ForegroundIdentityMismatch)?;
            let identity = crate::observation::native_sessions(&self.socket)
                .await
                .map_err(|_| Rejection::ObservationUnavailable)?
                .into_iter()
                .find(|identity| identity.target == *target && identity.agent_label == "claude")
                .ok_or(Rejection::AgentSessionMissing)?;
            tokio::task::spawn_blocking(move || {
                let socket = claude_socket(pid).ok_or(Rejection::SocketMissing)?;
                let config = claude_process_config(pid).ok_or(Rejection::ObservationUnavailable)?;
                verify_claude_registry(&config, pid, &socket.path, &identity.id)?;
                Ok(socket)
            })
            .await
            .map_err(|_| Rejection::ObservationUnavailable)?
        })
    }

    #[cfg(target_os = "macos")]
    fn native_socket_diagnostic<'a>(
        &'a self,
        target: &'a azami_plugin::TargetId,
    ) -> HostFuture<'a, Result<NativeSocket, NativeRouteRejection>> {
        Box::pin(macos_claude_socket(
            &self.socket,
            target,
            Path::new("/private/tmp/cc-socks"),
            claude_process_config,
            self.diagnostic,
        ))
    }

    fn submit<'a>(&'a self, submission: Submission<'a>) -> HostFuture<'a, SubmissionOutcome> {
        // The supported Herdr socket schema provides no atomic expected-session
        // guard. A prior pane lookup or agent.wait cannot substitute for it.
        Box::pin(async move {
            if Instant::now() >= submission.deadline {
                SubmissionOutcome::DefinitiveNonSubmission(NonSubmissionReason::DeadlineExpired)
            } else {
                SubmissionOutcome::Unavailable
            }
        })
    }
}

#[cfg(target_os = "linux")]
fn claude_socket(process_id: u32) -> Option<NativeSocket> {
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
    Some(NativeSocket {
        path: candidates.into_iter().next()?,
        process_id,
    })
}

#[cfg(target_os = "linux")]
fn claude_process_config(pid: u32) -> Option<PathBuf> {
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
    claude_config_from_environment(bytes[..bytes.len() - 1].split(|byte| *byte == 0))
}

#[cfg(target_os = "macos")]
fn claude_process_config(pid: u32) -> Option<PathBuf> {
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
    claude_config_from_environment(process.environ().iter().map(|entry| entry.as_bytes()))
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn claude_config_from_environment<'a>(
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
    if let Some(config) = config.filter(|path| !path.as_os_str().is_empty()) {
        return config.is_absolute().then(|| config.to_path_buf());
    }
    home.filter(|path| path.is_absolute())
        .map(|path| path.join(".claude"))
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn verify_claude_registry(
    config: &Path,
    pid: u32,
    socket: &Path,
    expected_session: &str,
) -> Result<(), NativeRouteRejection> {
    use std::fs::{self, File};
    use std::io::Read as _;
    use std::os::unix::fs::{FileTypeExt as _, MetadataExt as _};

    use rustix::fs::{Mode, OFlags, open, openat};

    use NativeRouteRejection as Rejection;

    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Registration {
        pid: u32,
        session_id: String,
        messaging_socket_path: PathBuf,
    }

    const MAX_RECORD_BYTES: u64 = 16 * 1024;
    let unavailable = Rejection::ObservationUnavailable;
    let socket_metadata = fs::symlink_metadata(socket).map_err(|_| unavailable)?;
    if !socket_metadata.file_type().is_socket() {
        return Err(unavailable);
    }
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
    // Claude can create a group-writable file under umask 002. A private
    // directory prevents other users from reaching that file.
    let private_directory = directory.uid() == metadata.uid() && directory.mode() & 0o077 == 0;
    if !metadata.is_file()
        || metadata.uid() != socket_metadata.uid()
        || (metadata.mode() & 0o022 != 0 && !private_directory)
        || metadata.modified().map_err(|_| unavailable)?
            < socket_metadata.modified().map_err(|_| unavailable)?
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
    let registration: Registration = serde_json::from_slice(&bytes).map_err(|_| unavailable)?;
    if registration.pid != pid
        || registration.session_id.is_empty()
        || !registration.messaging_socket_path.is_absolute()
        || fs::canonicalize(registration.messaging_socket_path).map_err(|_| unavailable)?
            != fs::canonicalize(socket).map_err(|_| unavailable)?
    {
        return Err(unavailable);
    }
    if registration.session_id != expected_session {
        return Err(Rejection::AgentSessionMismatch);
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn default_diagnostic(line: &str) {
    use std::io::Write as _;
    let _ = writeln!(std::io::stderr().lock(), "{line}");
}

#[cfg(target_os = "macos")]
async fn macos_claude_socket(
    herdr: &Path,
    target: &azami_plugin::TargetId,
    root: &Path,
    process_config: impl FnOnce(u32) -> Option<PathBuf> + Send + 'static,
    diagnostic: fn(&str),
) -> Result<NativeSocket, NativeRouteRejection> {
    let uid =
        macos_worker_effective_uid().ok_or(NativeRouteRejection::WorkerIdentityUnavailable)?;
    let observed = verify_macos_foreground(herdr, target, root, uid).await?;
    let identity = crate::observation::macos_claude_session(herdr, target).await?;
    let pid = observed.agent.pid;
    let path = observed.path.clone();
    let expected_session = identity.id.clone();
    tokio::task::spawn_blocking(move || {
        let config = process_config(pid).ok_or(NativeRouteRejection::ObservationUnavailable)?;
        verify_claude_registry(&config, pid, &path, &expected_session)
    })
    .await
    .map_err(|_| NativeRouteRejection::ObservationUnavailable)??;
    let current = verify_macos_foreground(herdr, target, root, uid).await?;
    if current.agent.pid == observed.agent.pid
        && current.metadata.generation != observed.metadata.generation
    {
        return Err(NativeRouteRejection::ProcessGenerationMismatch);
    }
    if current != observed {
        if current.agent == observed.agent && current.auxiliary != observed.auxiliary {
            return Err(NativeRouteRejection::ForegroundAuxiliary(
                ForegroundAuxiliaryRejection::IdentityChanged,
            ));
        }
        return Err(NativeRouteRejection::ForegroundChanged);
    }
    if observed.auxiliary.is_some() {
        diagnostic(
            &serde_json::json!({
                "event": "native_foreground_auxiliary",
                "classification": "accepted",
                "reason": "verified_apple_sleep_prevention_child",
            })
            .to_string(),
        );
    }
    Ok(NativeSocket {
        path: observed.path,
        process_id: observed.agent.pid,
        process_generation: observed.metadata.generation,
        identity,
    })
}

#[cfg(target_os = "macos")]
#[derive(PartialEq)]
struct VerifiedMacosForeground {
    agent: crate::observation::ForegroundProcess,
    metadata: MacosProcessIdentity,
    auxiliary: Option<(crate::observation::ForegroundProcess, MacosProcessIdentity)>,
    path: PathBuf,
}

#[cfg(target_os = "macos")]
async fn verify_macos_foreground(
    herdr: &Path,
    target: &azami_plugin::TargetId,
    root: &Path,
    uid: u32,
) -> Result<VerifiedMacosForeground, NativeRouteRejection> {
    use ForegroundAuxiliaryRejection as Auxiliary;

    let mut processes = crate::observation::foreground_processes(herdr, target)
        .await?
        .into_iter();
    let first = processes
        .next()
        .ok_or(NativeRouteRejection::ForegroundEmpty)?;
    let Some(second) = processes.next() else {
        if first.pid == 0 || first.name.is_empty() {
            return Err(NativeRouteRejection::ForegroundIdentityMismatch);
        }
        let metadata = macos_process_identity(first.pid, &first.name, uid)?;
        let path = private_macos_socket_path(root, first.pid, uid)?;
        return Ok(VerifiedMacosForeground {
            agent: first,
            metadata,
            auxiliary: None,
            path,
        });
    };
    let rejected = NativeRouteRejection::ForegroundAuxiliary;
    if processes.next().is_some() {
        return Err(rejected(Auxiliary::AmbiguousCandidates));
    }
    // A socket identifies a Claude candidate. Require independent proof
    // of the other foreground process's role.
    let (agent, auxiliary, path) = match (
        private_macos_socket_path(root, first.pid, uid),
        private_macos_socket_path(root, second.pid, uid),
    ) {
        (Ok(path), Err(NativeRouteRejection::SocketMissing)) => (first, second, path),
        (Err(NativeRouteRejection::SocketMissing), Ok(path)) => (second, first, path),
        _ => return Err(rejected(Auxiliary::AmbiguousCandidates)),
    };
    let metadata = macos_process_identity(agent.pid, &agent.name, uid)?;
    let child = verify_macos_auxiliary_identity(&auxiliary, uid, agent.pid, metadata.generation)
        .map_err(rejected)?;
    verify_apple_sleep_prevention_signature(auxiliary.pid)
        .await
        .map_err(rejected)?;
    if macos_process_identity(auxiliary.pid, &auxiliary.name, uid) != Ok(child) {
        return Err(rejected(Auxiliary::IdentityChanged));
    }
    Ok(VerifiedMacosForeground {
        agent,
        metadata,
        auxiliary: Some((auxiliary, child)),
        path,
    })
}

#[cfg(target_os = "macos")]
async fn verify_apple_sleep_prevention_signature(
    pid: u32,
) -> Result<(), ForegroundAuxiliaryRejection> {
    use ForegroundAuxiliaryRejection as Auxiliary;
    use std::{process::Stdio, time::Duration};

    // Verify the code signature of the running process at this PID.
    let mut verifier = tokio::process::Command::new("/usr/bin/codesign");
    verifier
        .args([
            "--verify",
            "--test-requirement",
            r#"=identifier "com.apple.caffeinate" and anchor apple"#,
        ])
        .arg(pid.to_string())
        .env_clear()
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    match tokio::time::timeout(Duration::from_secs(1), verifier.status()).await {
        Ok(Ok(status)) if status.success() => Ok(()),
        Ok(Ok(_)) => Err(Auxiliary::SignatureRejected),
        Ok(Err(_)) => Err(Auxiliary::SignatureUnavailable),
        Err(_) => Err(Auxiliary::SignatureTimedOut),
    }
}

#[cfg(target_os = "macos")]
fn macos_worker_effective_uid() -> Option<u32> {
    use proc_pidinfo::{ProcBSDInfo, proc_pidinfo_self};

    let info = proc_pidinfo_self::<ProcBSDInfo>().ok()??;
    (info.pbi_pid.0 == std::process::id()).then_some(info.pbi_uid)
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
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct MacosProcessIdentity {
    generation: std::num::NonZeroU64,
    parent_id: u32,
}

#[cfg(target_os = "macos")]
fn verify_macos_auxiliary_identity(
    auxiliary: &crate::observation::ForegroundProcess,
    uid: u32,
    agent_pid: u32,
    agent_generation: std::num::NonZeroU64,
) -> Result<MacosProcessIdentity, ForegroundAuxiliaryRejection> {
    let child = macos_process_identity(auxiliary.pid, &auxiliary.name, uid)
        .map_err(|_| ForegroundAuxiliaryRejection::IdentityUnavailable)?;
    if child.parent_id != agent_pid || child.generation < agent_generation {
        return Err(ForegroundAuxiliaryRejection::ParentOrGenerationMismatch);
    }
    Ok(child)
}

#[cfg(target_os = "macos")]
fn macos_process_identity(
    pid: u32,
    name: &str,
    uid: u32,
) -> Result<MacosProcessIdentity, NativeRouteRejection> {
    use proc_pidinfo::{Pid, ProcBSDInfo, proc_pidinfo};

    let unavailable = NativeRouteRejection::ProcessUnavailable;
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
        return Err(NativeRouteRejection::ForegroundIdentityMismatch);
    }
    if info.pbi_uid != uid {
        return Err(NativeRouteRejection::ProcessUidMismatch);
    }
    if info.pbi_start_tvusec >= 1_000_000 {
        return Err(unavailable);
    }
    info.pbi_start_tvsec
        .checked_mul(1_000_000)
        .and_then(|seconds| seconds.checked_add(info.pbi_start_tvusec))
        .and_then(std::num::NonZeroU64::new)
        .map(|generation| MacosProcessIdentity {
            generation,
            parent_id: info.pbi_ppid.0,
        })
        .ok_or(unavailable)
}

#[cfg(target_os = "macos")]
fn private_macos_socket_path(
    root: &Path,
    pid: u32,
    uid: u32,
) -> Result<PathBuf, NativeRouteRejection> {
    use std::{
        fs,
        io::ErrorKind,
        os::unix::fs::{FileTypeExt, MetadataExt},
    };

    if pid == 0 {
        return Err(NativeRouteRejection::ProcessUnavailable);
    }
    let metadata = |path: &Path| {
        fs::symlink_metadata(path).map_err(|err| match err.kind() {
            ErrorKind::NotFound => NativeRouteRejection::SocketMissing,
            _ => NativeRouteRejection::SocketMetadataUnavailable,
        })
    };
    let directory = metadata(root)?;
    if !directory.is_dir() || directory.uid() != uid || directory.mode() & 0o077 != 0 {
        return Err(NativeRouteRejection::SocketPermissions);
    }
    let path = root.join(format!("{pid}.sock"));
    let entry = metadata(&path)?;
    if !entry.file_type().is_socket() || entry.uid() != uid || entry.mode() & 0o077 != 0 {
        return Err(NativeRouteRejection::SocketPermissions);
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use std::{num::NonZeroU64, time::Duration};

    use azami_plugin::{SessionId, TargetId};

    use super::*;

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn reads_the_target_process_config_directory() {
        use std::io::{BufRead as _, BufReader};
        use std::process::Stdio;

        let dir = tempfile::tempdir_in("/tmp").unwrap();
        let config = dir.path().join("Claude test config");
        let mut child = std::process::Command::new("/bin/sh")
            .args(["-c", "echo ready; read -r ignored"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .env_clear()
            .env("HOME", dir.path())
            .env("CLAUDE_CONFIG_DIR", &config)
            .spawn()
            .unwrap();
        let mut ready = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut ready)
            .unwrap();
        assert_eq!(ready, "ready\n");
        let result = claude_process_config(child.id());
        drop(child.stdin.take());
        child.wait().unwrap();
        assert_eq!(result, Some(config));
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn requires_a_matching_claude_registry_entry() {
        use std::{
            fs,
            os::unix::{fs::PermissionsExt, net::UnixListener},
        };

        let dir = tempfile::tempdir_in("/tmp").unwrap();
        let pid = 42;
        let path = dir.path().join("42.sock");
        let wrong_path = dir.path().join("43.sock");
        let _listener = UnixListener::bind(&path).unwrap();
        let _other_listener = UnixListener::bind(&wrong_path).unwrap();
        let entries = dir.path().join("sessions");
        fs::create_dir(&entries).unwrap();
        fs::set_permissions(&entries, fs::Permissions::from_mode(0o700)).unwrap();
        let record = entries.join("42.json");

        assert_eq!(
            verify_claude_registry(dir.path(), pid, &path, "bound"),
            Err(NativeRouteRejection::ObservationUnavailable)
        );
        for (registered_pid, registered_path, session, expected) in [
            (pid, &path, "bound", Ok(())),
            (
                pid,
                &path,
                "replacement",
                Err(NativeRouteRejection::AgentSessionMismatch),
            ),
            (
                43,
                &path,
                "bound",
                Err(NativeRouteRejection::ObservationUnavailable),
            ),
            (
                pid,
                &wrong_path,
                "bound",
                Err(NativeRouteRejection::ObservationUnavailable),
            ),
        ] {
            fs::write(
                &record,
                serde_json::json!({
                    "pid": registered_pid,
                    "sessionId": session,
                    "messagingSocketPath": registered_path,
                })
                .to_string(),
            )
            .unwrap();
            assert_eq!(
                verify_claude_registry(dir.path(), pid, &path, "bound"),
                expected
            );
        }
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn accepts_umask_002_registration_only_in_a_private_directory() {
        use std::{
            fs,
            os::unix::{fs::PermissionsExt, net::UnixListener},
        };

        let dir = tempfile::tempdir_in("/tmp").unwrap();
        let socket = dir.path().join("42.sock");
        let _listener = UnixListener::bind(&socket).unwrap();
        let sessions = dir.path().join("sessions");
        fs::create_dir(&sessions).unwrap();
        let record = sessions.join("42.json");
        fs::write(
            &record,
            serde_json::json!({"pid": 42, "sessionId": "bound", "messagingSocketPath": socket})
                .to_string(),
        )
        .unwrap();
        fs::set_permissions(&record, fs::Permissions::from_mode(0o664)).unwrap();

        fs::set_permissions(&sessions, fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(
            verify_claude_registry(dir.path(), 42, &socket, "bound"),
            Ok(())
        );
        fs::set_permissions(&sessions, fs::Permissions::from_mode(0o770)).unwrap();
        assert_eq!(
            verify_claude_registry(dir.path(), 42, &socket, "bound"),
            Err(NativeRouteRejection::ObservationUnavailable),
        );
    }

    #[cfg(target_os = "macos")]
    #[tokio::test]
    async fn macos_socket_accepts_a_verified_apple_sleep_prevention_child() {
        assert!(
            macos_foreground_companion_fixture(
                "/usr/bin/caffeinate",
                &["-i", "-t", "6"],
                false,
                "native-session"
            )
            .await
            .is_ok()
        );
    }

    #[cfg(target_os = "macos")]
    #[tokio::test]
    async fn macos_socket_rejects_an_unverified_child_and_a_second_route_candidate() {
        for (binary, args, second_socket, expected) in [
            (
                "/bin/sleep",
                &["6"][..],
                false,
                ForegroundAuxiliaryRejection::SignatureRejected,
            ),
            (
                "/usr/bin/caffeinate",
                &["-i", "-t", "6"][..],
                true,
                ForegroundAuxiliaryRejection::AmbiguousCandidates,
            ),
        ] {
            assert_eq!(
                macos_foreground_companion_fixture(binary, args, second_socket, "native-session")
                    .await,
                Err(NativeRouteRejection::ForegroundAuxiliary(expected))
            );
        }
    }

    #[cfg(target_os = "macos")]
    #[tokio::test]
    async fn macos_socket_rejects_a_stale_herdr_session_before_input() {
        assert_eq!(
            macos_foreground_companion_fixture(
                "/usr/bin/caffeinate",
                &["-i", "-t", "6"],
                false,
                "replacement-session",
            )
            .await,
            Err(NativeRouteRejection::AgentSessionMismatch)
        );
    }

    #[cfg(target_os = "macos")]
    async fn macos_foreground_companion_fixture(
        binary: &str,
        args: &[&str],
        second_socket: bool,
        registered_session: &str,
    ) -> Result<NativeSocket, NativeRouteRejection> {
        use proc_pidinfo::{Pid, ProcBSDInfo, proc_pidinfo, proc_pidinfo_self};
        use std::{fs, os::unix::fs::PermissionsExt, process::Stdio};
        use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader};
        use tokio::net::UnixListener;

        let directory = tempfile::tempdir_in("/tmp").unwrap();
        let root = directory.path().join("cc-socks");
        fs::create_dir(&root).unwrap();
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        let herdr_path = directory.path().join("herdr.sock");
        let herdr = UnixListener::bind(&herdr_path).unwrap();
        let pid = std::process::id();
        let path = root.join(format!("{pid}.sock"));
        let _listener = UnixListener::bind(&path).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        let registry = directory.path().join("sessions");
        fs::create_dir(&registry).unwrap();
        fs::set_permissions(&registry, fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(
            registry.join(format!("{pid}.json")),
            serde_json::json!({
                "pid": pid,
                "sessionId": registered_session,
                "messagingSocketPath": path,
            })
            .to_string(),
        )
        .unwrap();
        let agent_info = proc_pidinfo_self::<ProcBSDInfo>().unwrap().unwrap();
        let mut child = std::process::Command::new(binary)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let helper_pid = child.id();
        let _second_listener = second_socket.then(|| {
            let path = root.join(format!("{helper_pid}.sock"));
            let listener = UnixListener::bind(&path).unwrap();
            fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
            listener
        });
        let helper_info = proc_pidinfo::<ProcBSDInfo>(Pid(helper_pid))
            .unwrap()
            .unwrap();
        let target = TargetId("pane".into());
        let serve = async {
            loop {
                let (connection, _) = herdr.accept().await.unwrap();
                let mut stream = BufReader::new(connection);
                let mut line = String::new();
                stream.read_line(&mut line).await.unwrap();
                let request: serde_json::Value = serde_json::from_str(&line).unwrap();
                let result = match request["method"].as_str().unwrap() {
                    "pane.process_info" => serde_json::json!({
                        "type": "pane_process_info",
                        "process_info": {"pane_id": "pane", "foreground_processes": [
                            {"pid": pid, "name": bsd_process_name(&agent_info.pbi_comm).unwrap()},
                            {"pid": helper_pid, "name": bsd_process_name(&helper_info.pbi_comm).unwrap()}
                        ]}
                    }),
                    "session.snapshot" => serde_json::json!({
                        "type": "session_snapshot",
                        "snapshot": {"panes": [{"pane_id": "pane", "agent_session": {
                            "source": "herdr:claude", "agent": "claude", "kind": "id", "value": "native-session"
                        }}]}
                    }),
                    other => panic!("unexpected Herdr request: {other}"),
                };
                let response = serde_json::json!({"id": request["id"], "result": result});
                stream
                    .get_mut()
                    .write_all(format!("{response}\n").as_bytes())
                    .await
                    .unwrap();
            }
        };
        let config = directory.path().to_path_buf();
        let selected = tokio::time::timeout(Duration::from_secs(4), async {
            tokio::select! {
                value = macos_claude_socket(&herdr_path, &target, &root, move |_| Some(config), default_diagnostic) => value,
                () = serve => unreachable!(),
            }
        })
        .await;
        let _ = child.kill();
        child.wait().unwrap();
        let selected = selected.unwrap()?;
        assert_eq!(selected.process_id, pid);
        assert_eq!(selected.path, path);
        Ok(selected)
    }

    #[cfg(target_os = "macos")]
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
        let uid = macos_worker_effective_uid().unwrap();
        let path = root.join(format!("{pid}.sock"));
        assert_eq!(
            private_macos_socket_path(&root, pid, uid),
            Err(NativeRouteRejection::SocketMissing)
        );
        let listener = UnixListener::bind(&path).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(private_macos_socket_path(&root, pid, uid), Ok(path.clone()));
        assert_eq!(
            private_macos_socket_path(&root, pid, uid ^ 1),
            Err(NativeRouteRejection::SocketPermissions)
        );
        assert_eq!(
            private_macos_socket_path(&root, 0, uid),
            Err(NativeRouteRejection::ProcessUnavailable)
        );
        fs::set_permissions(&root, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(
            private_macos_socket_path(&root, pid, uid),
            Err(NativeRouteRejection::SocketPermissions)
        );
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        drop(listener);
        fs::remove_file(&path).unwrap();
        let decoy = temp.path().join("decoy.sock");
        let _decoy = UnixListener::bind(&decoy).unwrap();
        std::os::unix::fs::symlink(&decoy, &path).unwrap();
        assert_eq!(
            private_macos_socket_path(&root, pid, uid),
            Err(NativeRouteRejection::SocketPermissions)
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_auxiliary_rejects_a_different_parent_an_older_generation_or_a_different_uid() {
        use proc_pidinfo::{ProcBSDInfo, proc_pidinfo_self};

        let info = proc_pidinfo_self::<ProcBSDInfo>().unwrap().unwrap();
        let auxiliary = crate::observation::ForegroundProcess {
            pid: std::process::id(),
            name: bsd_process_name(&info.pbi_comm).unwrap(),
        };
        let child = macos_process_identity(auxiliary.pid, &auxiliary.name, info.pbi_uid).unwrap();
        let newer_generation = child.generation.checked_add(1).unwrap();
        let unrelated_pid = auxiliary.pid;
        assert_ne!(unrelated_pid, child.parent_id);

        assert_eq!(
            verify_macos_auxiliary_identity(
                &auxiliary,
                info.pbi_uid,
                child.parent_id,
                child.generation
            ),
            Ok(child),
        );
        assert_eq!(
            verify_macos_auxiliary_identity(
                &auxiliary,
                info.pbi_uid,
                unrelated_pid,
                child.generation
            ),
            Err(ForegroundAuxiliaryRejection::ParentOrGenerationMismatch),
        );
        assert_eq!(
            verify_macos_auxiliary_identity(
                &auxiliary,
                info.pbi_uid,
                child.parent_id,
                newer_generation
            ),
            Err(ForegroundAuxiliaryRejection::ParentOrGenerationMismatch),
        );
        assert_eq!(
            verify_macos_auxiliary_identity(
                &auxiliary,
                info.pbi_uid ^ 1,
                child.parent_id,
                child.generation
            ),
            Err(ForegroundAuxiliaryRejection::IdentityUnavailable),
        );
    }

    #[cfg(target_os = "macos")]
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
            Err(NativeRouteRejection::ProcessUidMismatch)
        );
        assert_eq!(
            macos_process_identity(pid, "different-name", info.pbi_uid),
            Err(NativeRouteRejection::ForegroundIdentityMismatch)
        );
        assert_eq!(
            macos_process_identity(0, &name, info.pbi_uid),
            Err(NativeRouteRejection::ProcessUnavailable)
        );
    }

    #[test]
    fn socket_discovery_prefers_the_herdr_environment_and_falls_back_to_config_home() {
        let explicit = Path::new("/runtime/session.sock");
        let xdg = Path::new("/settings");
        let home = Path::new("/home/worker");
        assert_eq!(
            herdr_socket_path(Some(explicit), Some(xdg), Some(home)),
            Some(explicit.into())
        );
        assert_eq!(
            herdr_socket_path(None, Some(xdg), Some(home)),
            Some(xdg.join("herdr/herdr.sock"))
        );
        assert_eq!(
            herdr_socket_path(None, Some(Path::new("relative")), Some(home)),
            Some(home.join(".config/herdr/herdr.sock"))
        );
        assert_eq!(herdr_socket_path(None, None, None), None);
    }

    #[tokio::test]
    async fn host_reports_unavailable_and_preserves_deadline_expiry() {
        let host = HerdrWorkerProvider::new(PathBuf::from("unused.sock"))
            .activate(ProviderSettings::new(NonZeroU64::new(5_000).unwrap()))
            .unwrap();
        let target = TargetId("pane".into());
        let session = SessionId("bound".into());
        let request = |deadline| Submission {
            target: &target,
            expected_session: &session,
            text: "text",
            deadline,
        };

        assert_eq!(
            host.submit(request(Instant::now() + Duration::from_secs(5)))
                .await,
            SubmissionOutcome::Unavailable
        );
        assert_eq!(
            host.submit(request(Instant::now())).await,
            SubmissionOutcome::DefinitiveNonSubmission(NonSubmissionReason::DeadlineExpired)
        );
    }
}
