use std::{
    env,
    ffi::OsStr,
    os::unix::fs::FileTypeExt as _,
    path::{Path, PathBuf},
    sync::Arc,
    time::Instant,
};

use azami_plugin::worker::NativeSessionIdentity;
use azami_plugin::{
    HostFuture, HostUnavailable, NonSubmissionReason, ObservationSubscription, ProviderSettings,
    Submission, SubmissionOutcome, WorkerHost, WorkerProvider,
};
#[cfg(any(target_os = "linux", target_os = "macos"))]
use azami_plugin::{
    PaneObservation, TargetId,
    worker::{
        NativeRouteRejection, PaneQualifier, StampedForeground, TerminalHost, TerminalInventory,
    },
};

/// The bundled Worker provider for a configured local Herdr socket.
#[derive(Default)]
pub struct HerdrWorkerProvider {
    socket: Option<Arc<PathBuf>>,
}

impl HerdrWorkerProvider {
    /// Use the socket selected by the Worker for its local Herdr session.
    pub fn new(socket: PathBuf) -> Self {
        Self {
            socket: Some(Arc::new(socket)),
        }
    }
    /// Open a host with the same socket selection as Worker activation.
    ///
    /// # Errors
    /// Returns an error if no local socket path can be resolved.
    pub fn host(&self, socket: Option<&Path>) -> Result<HerdrWorkerHost, HerdrSocketError> {
        let socket = socket
            .map(|path| Arc::new(path.to_owned()))
            .or_else(|| self.socket.clone());
        let socket = match socket {
            Some(socket) => socket,
            None => {
                let explicit = env::var_os("HERDR_SOCKET_PATH");
                let session = env::var_os("HERDR_SESSION");
                let xdg = env::var_os("XDG_CONFIG_HOME");
                let home = env::var_os("HOME");
                Arc::new(herdr_socket_path(
                    explicit.as_deref().map(Path::new),
                    session.as_deref(),
                    xdg.as_deref().map(Path::new),
                    home.as_deref().map(Path::new),
                )?)
            }
        };
        Ok(HerdrWorkerHost {
            socket,
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            owned: std::sync::OnceLock::new(),
        })
    }
}

impl WorkerProvider for HerdrWorkerProvider {
    fn activate(&self, settings: ProviderSettings) -> Result<Box<dyn WorkerHost>, HostUnavailable> {
        let host = self
            .host(settings.socket_path())
            .map_err(|_| HostUnavailable)?;
        Ok(Box::new(host))
    }
}

/// Invalid configuration for Herdr socket selection.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum HerdrSocketError {
    /// The session name is invalid.
    #[error(
        "Correct or unset HERDR_SESSION. Use 1–64 ASCII letters, digits, dots, underscores, or hyphens, excluding '.' and '..'."
    )]
    InvalidSession,
    /// There is no usable configuration directory.
    #[error("Set an absolute XDG_CONFIG_HOME or HOME to locate the Herdr socket.")]
    MissingConfigDirectory,
}

/// Resolve the local Herdr socket, giving explicit paths and sessions priority.
///
/// # Errors
/// Returns a configuration error for an invalid session or missing base directory.
pub fn herdr_socket_path(
    explicit: Option<&Path>,
    session: Option<&OsStr>,
    xdg: Option<&Path>,
    home: Option<&Path>,
) -> Result<PathBuf, HerdrSocketError> {
    if let Some(explicit) = explicit.filter(|path| !path.as_os_str().is_empty()) {
        return Ok(explicit.to_owned());
    }
    let session = session
        .map(|session| {
            let name = session.to_str().ok_or(HerdrSocketError::InvalidSession)?;
            if name.is_empty()
                || name.len() > 64
                || matches!(name, "." | "..")
                || !name
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
            {
                return Err(HerdrSocketError::InvalidSession);
            }
            Ok(name)
        })
        .transpose()?;
    let herdr = xdg
        .filter(|path| path.is_absolute())
        .map(Path::to_path_buf)
        .or_else(|| {
            home.filter(|path| path.is_absolute())
                .map(|path| path.join(".config"))
        })
        .ok_or(HerdrSocketError::MissingConfigDirectory)?
        .join("herdr");
    let unnamed = herdr.join("herdr.sock");
    match session {
        Some("default") => Ok(unnamed),
        Some(name) => Ok(herdr.join("sessions").join(name).join("herdr.sock")),
        None => {
            use rustix::io::Errno;

            let main = herdr.join("sessions/main/herdr.sock");
            if main
                .metadata()
                .is_ok_and(|entry| entry.file_type().is_socket())
                && matches!(
                    connect_socket(&unnamed),
                    Err(Errno::CONNREFUSED | Errno::NOENT | Errno::NOTDIR | Errno::NOTSOCK)
                )
                && connect_socket(&main).is_ok()
            {
                return Ok(main);
            }
            Ok(unnamed)
        }
    }
}

// A nonblocking connect avoids hanging on a full listen queue. Only the
// existing service probe checks for a Herdr response.
fn connect_socket(path: &Path) -> rustix::io::Result<()> {
    use rustix::{
        io::{FdFlags, fcntl_setfd, ioctl_fionbio},
        net::{AddressFamily, SocketAddrUnix, SocketType, connect, socket},
    };

    let address = SocketAddrUnix::new(path)?;
    let stream = socket(AddressFamily::UNIX, SocketType::STREAM, None)?;
    fcntl_setfd(&stream, FdFlags::CLOEXEC)?;
    ioctl_fionbio(&stream, true)?;
    connect(&stream, &address)
}

/// A local Herdr host with a fixed socket path.
pub struct HerdrWorkerHost {
    pub(crate) socket: Arc<PathBuf>,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    owned: std::sync::OnceLock<tokio::sync::watch::Receiver<crate::observation::PaneLaunches>>,
}

impl HerdrWorkerHost {
    /// Attach the native launch observations to the existing pane subscription.
    ///
    /// # Errors
    /// Returns an error if a launch subscription is already attached.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub fn enable_owned_observations(
        &self,
        observations: tokio::sync::watch::Receiver<crate::observation::PaneLaunches>,
    ) -> Result<(), HostUnavailable> {
        self.owned.set(observations).map_err(|_| HostUnavailable)
    }

    /// Read foreground process IDs from the current terminal instance.
    ///
    /// # Errors
    /// Returns an error when the instance or pane cannot be verified.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub async fn terminal_foreground(
        &self,
        target: &azami_plugin::TargetId,
    ) -> Result<azami_plugin::worker::TerminalForeground, HostUnavailable> {
        crate::observation::terminal_foreground(&self.socket, target).await
    }
}

impl WorkerHost for HerdrWorkerHost {
    fn observe(&self) -> HostFuture<'_, Result<ObservationSubscription, HostUnavailable>> {
        Box::pin(crate::observation::observe_qualified(
            Arc::clone(&self.socket),
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            (None, self.owned.get().cloned()),
        ))
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn supports_owned_observations(&self) -> bool {
        self.owned.get().is_some()
    }

    fn native_sessions(
        &self,
    ) -> HostFuture<'_, Result<Vec<NativeSessionIdentity>, HostUnavailable>> {
        Box::pin(crate::observation::native_sessions(&self.socket))
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    fn is_foreground_process<'a>(
        &'a self,
        target: &'a azami_plugin::TargetId,
        pid: u32,
    ) -> HostFuture<'a, Result<bool, HostUnavailable>> {
        Box::pin(async move {
            let processes = crate::observation::foreground_processes(&self.socket, target)
                .await
                .map_err(|_| HostUnavailable)?;
            Ok(pid != 0 && processes.iter().any(|process| process.pid == pid))
        })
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

#[cfg(any(target_os = "linux", target_os = "macos"))]
impl TerminalHost for HerdrWorkerHost {
    fn wait_for_session<'a>(
        &'a self,
        target: &'a azami_plugin::TargetId,
        agent: &'a str,
        session: &'a str,
    ) -> HostFuture<'a, bool> {
        Box::pin(crate::observation::wait_for_session(
            &self.socket,
            target,
            agent,
            session,
        ))
    }

    fn supports_owned_observations(&self) -> bool {
        WorkerHost::supports_owned_observations(self)
    }

    fn is_foreground_process<'a>(
        &'a self,
        target: &'a TargetId,
        pid: u32,
    ) -> HostFuture<'a, Result<bool, HostUnavailable>> {
        WorkerHost::is_foreground_process(self, target, pid)
    }

    fn submit<'a>(&'a self, submission: Submission<'a>) -> HostFuture<'a, SubmissionOutcome> {
        WorkerHost::submit(self, submission)
    }

    fn observe_qualified(
        &self,
        qualifier: Option<Box<dyn PaneQualifier>>,
    ) -> HostFuture<'_, Result<ObservationSubscription, HostUnavailable>> {
        Box::pin(crate::observation::observe_qualified(
            Arc::clone(&self.socket),
            (qualifier, self.owned.get().cloned()),
        ))
    }

    fn pane_at<'a>(
        &'a self,
        target: &'a TargetId,
    ) -> HostFuture<'a, Result<Option<PaneObservation>, HostUnavailable>> {
        Box::pin(crate::observation::session_at(&self.socket, target))
    }

    fn inventory<'a>(
        &'a self,
        target: Option<&'a TargetId>,
    ) -> HostFuture<'a, Result<TerminalInventory, HostUnavailable>> {
        Box::pin(crate::observation::inventory(&self.socket, target))
    }

    fn stamped_foreground<'a>(
        &'a self,
        target: &'a TargetId,
        uid: u32,
    ) -> HostFuture<'a, Result<StampedForeground, NativeRouteRejection>> {
        Box::pin(crate::observation::stamped_foreground(
            &self.socket,
            target,
            uid,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use azami_plugin::SessionId;
    use std::{num::NonZeroU64, time::Duration};
    #[test]
    fn socket_discovery_prefers_the_herdr_environment_and_falls_back_to_config_home() {
        let explicit = Path::new("/runtime/session.sock");
        let xdg = Path::new("/settings");
        let home = Path::new("/home/worker");
        assert_eq!(
            herdr_socket_path(Some(explicit), None, Some(xdg), Some(home)),
            Ok(explicit.into())
        );
        assert_eq!(
            herdr_socket_path(None, None, Some(xdg), Some(home)),
            Ok(xdg.join("herdr/herdr.sock"))
        );
        assert_eq!(
            herdr_socket_path(None, None, Some(Path::new("relative")), Some(home)),
            Ok(home.join(".config/herdr/herdr.sock"))
        );
        assert_eq!(
            herdr_socket_path(None, None, None, None),
            Err(HerdrSocketError::MissingConfigDirectory)
        );
    }

    #[test]
    fn socket_discovery_uses_main_when_the_unnamed_socket_is_absent() {
        use std::os::unix::net::UnixListener;

        let config = tempfile::tempdir_in("/tmp").unwrap();
        let directory = config.path().join("herdr");
        let default = directory.join("herdr.sock");
        let main = directory.join("sessions/main/herdr.sock");
        std::fs::create_dir_all(main.parent().unwrap()).unwrap();
        let resolve = |explicit| herdr_socket_path(explicit, None, Some(config.path()), None);

        std::fs::write(&main, "").unwrap();
        assert_eq!(resolve(None), Ok(default.clone()));
        std::fs::remove_file(&main).unwrap();
        let main_listener = UnixListener::bind(&main).unwrap();
        assert_eq!(resolve(None), Ok(main.clone()));
        std::fs::write(&default, "").unwrap();
        assert_eq!(resolve(None), Ok(main.clone()));
        std::fs::remove_file(&default).unwrap();
        let explicit = directory.join("custom.sock");
        assert_eq!(resolve(Some(&explicit)), Ok(explicit.clone()));

        let default_listener = UnixListener::bind(&default).unwrap();
        assert_eq!(resolve(None), Ok(default.clone()));
        drop(default_listener);
        assert_eq!(resolve(None), Ok(main));
        drop(main_listener);
        assert_eq!(resolve(None), Ok(default));
    }

    #[test]
    fn socket_discovery_keeps_the_requested_session() {
        use std::os::unix::{ffi::OsStrExt as _, net::UnixListener};

        let config = tempfile::tempdir_in("/tmp").unwrap();
        let directory = config.path().join("herdr");
        let default = directory.join("herdr.sock");
        let main = directory.join("sessions/main/herdr.sock");
        let named = directory.join("sessions/work-1.2_a/herdr.sock");
        std::fs::create_dir_all(main.parent().unwrap()).unwrap();
        std::fs::create_dir_all(named.parent().unwrap()).unwrap();
        let _main_listener = UnixListener::bind(&main).unwrap();
        let resolve = |explicit: Option<&Path>, session: &OsStr| {
            herdr_socket_path(explicit, Some(session), Some(config.path()), None)
        };

        assert_eq!(resolve(None, OsStr::new("work-1.2_a")), Ok(named.clone()));
        drop(UnixListener::bind(&named).unwrap());
        assert_eq!(resolve(None, OsStr::new("work-1.2_a")), Ok(named));
        assert_eq!(resolve(None, OsStr::new("default")), Ok(default.clone()));
        let _default_listener = UnixListener::bind(&default).unwrap();
        assert_eq!(resolve(None, OsStr::new("default")), Ok(default));
        for invalid in ["", ".", "..", "../main", "with space", &"x".repeat(65)] {
            assert_eq!(
                resolve(None, OsStr::new(invalid)),
                Err(HerdrSocketError::InvalidSession)
            );
        }
        assert_eq!(
            resolve(None, OsStr::from_bytes(&[0xff])),
            Err(HerdrSocketError::InvalidSession)
        );
        let explicit = directory.join("custom.sock");
        assert_eq!(
            resolve(Some(&explicit), OsStr::new("../invalid")),
            Ok(explicit.clone())
        );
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
