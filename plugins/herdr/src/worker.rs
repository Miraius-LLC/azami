#[cfg(any(target_os = "linux", target_os = "macos"))]
use azami_plugin::claude_process::{
    ForegroundProcess, ObservedConversation, ProcessConversation, process_arguments, process_stamp,
    worker_effective_uid,
};
use std::{
    env,
    ffi::OsStr,
    os::unix::fs::FileTypeExt as _,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Instant,
};

use azami_plugin::worker::{NativeSessionIdentity, ReceiptSessionMatch};
use azami_plugin::{
    HandoffEvidence, HostFuture, HostUnavailable, NonSubmissionReason, ObservationSubscription,
    ProviderSettings, Submission, SubmissionOutcome, WorkerHost, WorkerProvider,
};
#[cfg(any(target_os = "linux", target_os = "macos"))]
use azami_plugin::{
    PaneObservation, TargetId,
    worker::{PaneQualifier, StampedForeground, TerminalHost, TerminalInventory},
};
#[cfg(any(target_os = "linux", target_os = "macos"))]
use azami_plugin::{
    unix_process::ManagedForeground,
    worker::{NativeRouteRejection, NativeSocket},
};
use serde_json::json;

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
        let mut default_socket = None;
        let socket = match socket {
            Some(socket) => socket,
            None => {
                let explicit = env::var_os("HERDR_SOCKET_PATH");
                let session = env::var_os("HERDR_SESSION");
                let xdg = env::var_os("XDG_CONFIG_HOME");
                let home = env::var_os("HOME");
                let xdg = xdg.as_deref().map(Path::new);
                let home = home.as_deref().map(Path::new);
                if explicit.as_deref().is_none_or(OsStr::is_empty) && session.is_none() {
                    default_socket = Some(herdr_socket_path(
                        None,
                        Some(OsStr::new("default")),
                        xdg,
                        home,
                    )?);
                }
                Arc::new(herdr_socket_path(
                    explicit.as_deref().map(Path::new),
                    session.as_deref(),
                    xdg,
                    home,
                )?)
            }
        };
        Ok(HerdrWorkerHost {
            socket: Mutex::new(socket),
            default_socket,
            refresh: Arc::default(),
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            recorded: Mutex::default(),
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            observation: tokio::sync::watch::Sender::new(None),
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            owned: std::sync::OnceLock::new(),
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            codex_thread: None,
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            foreground_session: None,
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            claude_session: None,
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
    if let Some(explicit) = explicit.filter(|path| !path.is_empty()) {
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
        None => Ok(select_default_socket(&unnamed)),
    }
}

fn select_default_socket(unnamed: &Path) -> PathBuf {
    use crate::connection::connect_socket;
    use rustix::io::Errno;

    if let Some(directory) = unnamed.parent() {
        let main = directory.join("sessions/main/herdr.sock");
        if main
            .metadata()
            .is_ok_and(|entry| entry.file_type().is_socket())
            && matches!(
                connect_socket(unnamed),
                Err(Errno::CONNREFUSED | Errno::NOENT | Errno::NOTDIR | Errno::NOTSOCK)
            )
            && connect_socket(&main).is_ok_and(|(_, connected)| connected)
        {
            return main;
        }
    }
    unnamed.to_owned()
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) type CodexThreadProbe = for<'a> fn(
    &'a NativeSocket,
    Option<&'a mut Option<HostFuture<'static, Option<()>>>>,
) -> HostFuture<'a, Option<String>>;

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) type ForegroundSessionProbe = fn(
    u32,
    Option<&azami_plugin::claude_process::ProcessConversation>,
    Option<&azami_plugin::claude_process::SweepProcessIds>,
) -> Option<String>;

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) type ClaudeSessionProbe = for<'a> fn(
    &'a (dyn Fn() -> HostFuture<'a, Result<Vec<ForegroundProcess>, NativeRouteRejection>> + Sync),
) -> HostFuture<
    'a,
    Result<ObservedConversation, NativeRouteRejection>,
>;

/// A local Herdr host observing its selected session.
pub struct HerdrWorkerHost {
    socket: Mutex<Arc<PathBuf>>,
    default_socket: Option<PathBuf>,
    refresh: Arc<tokio::sync::Notify>,
    /// Seats recorded before this Worker started.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    recorded: Mutex<Vec<azami_plugin::worker::RecordedWindow>>,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    observation: tokio::sync::watch::Sender<Option<azami_plugin::worker::AdapterObservation>>,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    owned: std::sync::OnceLock<tokio::sync::watch::Receiver<crate::observation::PaneLaunches>>,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    codex_thread: Option<CodexThreadProbe>,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    foreground_session: Option<ForegroundSessionProbe>,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub(crate) claude_session: Option<ClaudeSessionProbe>,
}

impl HerdrWorkerHost {
    /// Read the health of the active observation without contacting the endpoint.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub fn observation_status(
        &self,
    ) -> tokio::sync::watch::Receiver<Option<azami_plugin::worker::AdapterObservation>> {
        self.observation.subscribe()
    }

    /// Qualify the selected windows from a single live terminal snapshot.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub async fn observe_selection(
        &self,
        sources: Vec<String>,
        qualifier: Box<dyn PaneQualifier>,
    ) -> Result<Vec<azami_plugin::PaneObservation>, HostUnavailable> {
        crate::observation::observe_selection(
            &self.socket_path(),
            sources,
            qualifier,
            self.codex_thread,
            self.foreground_session,
        )
        .await
    }

    /// Supply the Worker's conversation checks for dedicated and foreground sessions.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[must_use]
    pub fn with_session_probes(
        mut self,
        codex_thread: CodexThreadProbe,
        foreground: ForegroundSessionProbe,
        claude: ClaudeSessionProbe,
    ) -> Self {
        self.codex_thread = Some(codex_thread);
        self.foreground_session = Some(foreground);
        self.claude_session = Some(claude);
        self
    }

    pub(crate) fn socket_path(&self) -> Arc<PathBuf> {
        self.socket.lock().expect("Herdr socket path").clone()
    }

    fn observation_socket(&self) -> Arc<PathBuf> {
        let Some(default) = self.default_socket.as_deref() else {
            return self.socket_path();
        };
        let selected = Arc::new(select_default_socket(default));
        *self.socket.lock().expect("Herdr socket path") = selected.clone();
        selected
    }
}

fn no_input(reason: NonSubmissionReason) -> SubmissionOutcome {
    SubmissionOutcome::DefinitiveNonSubmission(reason)
}

/// Verify the caller's inherited pane hint at the active Worker's endpoint.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub async fn current_unix_pane(socket: PathBuf) -> Option<(PathBuf, TargetId)> {
    let pane = TargetId(
        std::env::var("HERDR_PANE_ID")
            .ok()
            .filter(|id| !id.is_empty())?,
    );
    let foreground = tokio::time::timeout(
        std::time::Duration::from_millis(500),
        crate::observation::terminal_foreground(&socket, &pane),
    )
    .await
    .ok()?
    .ok()?;
    foreground
        .pids
        .contains(&std::process::id())
        .then_some((socket, pane))
}

fn handed_off() -> SubmissionOutcome {
    SubmissionOutcome::ConfirmedHandoff(HandoffEvidence {
        socket_process: None,
        receipt_id: None,
        observed_at: None,
    })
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
        crate::observation::terminal_foreground(&self.socket_path(), target).await
    }
}

impl WorkerHost for HerdrWorkerHost {
    fn observe(&self) -> HostFuture<'_, Result<ObservationSubscription, HostUnavailable>> {
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        return self.observe_qualified(None);
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        Box::pin(crate::observation::observe_terminal(
            self.observation_socket(),
            Arc::clone(&self.refresh),
        ))
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn supports_owned_observations(&self) -> bool {
        self.owned.get().is_some()
    }

    fn window_id_at<'a>(
        &'a self,
        target: &'a azami_plugin::TargetId,
    ) -> HostFuture<'a, Result<Option<String>, HostUnavailable>> {
        Box::pin(async move { crate::observation::window_id_at(&self.socket_path(), target).await })
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn member_binding_at<'a>(
        &'a self,
        target: &'a azami_plugin::TargetId,
        expected: Option<&'a azami_plugin::SessionId>,
    ) -> HostFuture<'a, Result<Option<azami_plugin::SessionId>, HostUnavailable>> {
        Box::pin(async move {
            Ok(crate::observation::session_at(
                &self.socket_path(),
                target,
                expected,
                self.foreground_session,
                self.claude_session,
            )
            .await?
            .and_then(|pane| pane.session.map(|session| session.id)))
        })
    }

    fn native_sessions(
        &self,
    ) -> HostFuture<'_, Result<Vec<NativeSessionIdentity>, HostUnavailable>> {
        Box::pin(async move {
            crate::observation::native_sessions(
                &self.socket_path(),
                #[cfg(any(target_os = "linux", target_os = "macos"))]
                self.claude_session,
            )
            .await
        })
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    fn is_foreground_process<'a>(
        &'a self,
        target: &'a azami_plugin::TargetId,
        pid: u32,
    ) -> HostFuture<'a, Result<bool, HostUnavailable>> {
        Box::pin(async move {
            let processes = crate::observation::foreground_processes(&self.socket_path(), target)
                .await
                .map_err(|_| HostUnavailable)?;
            Ok(pid != 0 && processes.iter().any(|process| process.pid == pid))
        })
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn native_sessions_at<'a>(
        &'a self,
        target: &'a azami_plugin::TargetId,
    ) -> HostFuture<'a, Result<Vec<NativeSessionIdentity>, HostUnavailable>> {
        Box::pin(async move {
            crate::observation::native_sessions_at(
                &self.socket_path(),
                target,
                self.codex_thread,
                self.foreground_session,
                self.claude_session,
            )
            .await
        })
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    fn native_session_is_foreground<'a>(
        &'a self,
        identity: &'a NativeSessionIdentity,
    ) -> HostFuture<'a, Result<bool, HostUnavailable>> {
        Box::pin(async move {
            let socket = self.socket_path();
            let processes = crate::observation::foreground_processes(&socket, &identity.target)
                .await
                .map_err(|_| HostUnavailable)?;
            let sessions = crate::observation::native_sessions_at(
                &socket,
                &identity.target,
                self.codex_thread,
                self.foreground_session,
                self.claude_session,
            )
            .await?;
            if sessions.as_slice() != std::slice::from_ref(identity) {
                return Err(HostUnavailable);
            }
            Ok(processes.iter().any(|agent| {
                agent.pid != 0
                    && crate::observation::runtime_id(&agent.name)
                        == Some(identity.agent_label.as_str())
            }))
        })
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn native_socket_for_window<'a>(
        &'a self,
        identity: &'a NativeSessionIdentity,
        window_id: &'a str,
    ) -> HostFuture<'a, Result<Option<NativeSocket>, NativeRouteRejection>> {
        Box::pin(async move {
            Ok(
                window_codex_socket(&self.socket_path(), identity, window_id)
                    .await?
                    .map(|(socket, _)| socket),
            )
        })
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn receipt_session_match<'a>(
        &'a self,
        session_id: &'a str,
        agent: Option<&'a str>,
    ) -> HostFuture<'a, Result<ReceiptSessionMatch, HostUnavailable>> {
        Box::pin(async move {
            crate::observation::receipt_snapshot_match(&self.socket_path(), session_id, agent).await
        })
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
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

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn native_socket_diagnostic<'a>(
        &'a self,
        target: &'a azami_plugin::TargetId,
    ) -> HostFuture<'a, Result<NativeSocket, NativeRouteRejection>> {
        Box::pin(async move {
            resolve_claude(&self.socket_path(), target, self.claude_session)
                .await?
                .socket()
        })
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn native_socket_with_identity<'a>(
        &'a self,
        target: &'a azami_plugin::TargetId,
    ) -> HostFuture<'a, Result<(NativeSocket, NativeSessionIdentity), NativeRouteRejection>> {
        Box::pin(async move {
            let observed = resolve_claude(&self.socket_path(), target, self.claude_session).await?;
            let identity = observed.identity.clone();
            Ok((observed.socket()?, identity))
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

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn supports_first_input(&self) -> bool {
        true
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn submit_first_input<'a>(
        &'a self,
        target: &'a azami_plugin::TargetId,
        window_id: &'a str,
        text: &'a str,
        deadline: Instant,
    ) -> HostFuture<'a, SubmissionOutcome> {
        Box::pin(async move {
            use crate::observation::{first_input_is_ready, foreground_processes, fresh_window_at};

            let socket = self.socket_path();
            let ready = async {
                if !foreground_processes(&socket, target).await.is_ok_and(|processes| {
                    matches!(processes.as_slice(), [agent] if agent.pid != 0 && agent.name == "codex")
                }) || !fresh_window_at(&socket, target).await.is_ok_and(|window| window.as_deref() == Some(window_id)) {
                    self.refresh.notify_one();
                    return false;
                }
                // Do not let Azami answer a confirmation that belongs to the user.
                first_input_is_ready(&socket, target).await
            };
            if !tokio::time::timeout_at(deadline.into(), ready)
                .await
                .unwrap_or(false)
            {
                return SubmissionOutcome::Unavailable;
            }
            if dedicated_codex_may_be_present(window_id) {
                self.refresh.notify_one();
                return SubmissionOutcome::Unavailable;
            }
            match crate::observation::prompt_before(
                &socket,
                deadline.into(),
                json!({"target": target.0, "text": text}),
            )
            .await
            {
                Ok(reply) if reply["result"]["type"] == "agent_prompted" => handed_off(),
                Ok(reply)
                    if matches!(
                        reply["error"]["code"].as_str(),
                        Some(
                            "agent_not_found"
                                | "agent_not_ready"
                                | "agent_blocked"
                                | "empty_agent_prompt"
                        )
                    ) =>
                {
                    no_input(NonSubmissionReason::RejectedBeforeInput)
                }
                Ok(_) => SubmissionOutcome::Uncertain,
                Err(outcome) => outcome,
            }
        })
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
async fn window_codex_socket(
    socket: &Path,
    identity: &NativeSessionIdentity,
    window_id: &str,
) -> Result<Option<(NativeSocket, (u32, std::num::NonZeroU64))>, NativeRouteRejection> {
    use NativeRouteRejection as Rejection;
    let expected = codex_launch_directory(window_id).map(|directory| directory.join("app.sock"));
    let processes = crate::observation::foreground_processes(socket, &identity.target).await?;
    let uid = worker_effective_uid().ok_or(Rejection::WorkerIdentityUnavailable)?;
    let mut ordinary_parents = Vec::new();
    let mut unreadable = Vec::new();
    let mut client = None;
    let mut listener = None;
    let mut single_listener_args = None;
    #[cfg(test)]
    let process_arguments = |pid| {
        if CODEX_UNREADABLE_ARGV
            .try_with(|unreadable| *unreadable == Some(pid))
            .unwrap_or(false)
        {
            None
        } else {
            process_arguments(pid)
        }
    };
    for process in processes.iter().filter(|process| process.name == "codex") {
        let (stamp, parent) =
            process_stamp(process.pid, uid).ok_or(Rejection::ProcessUnavailable)?;
        let args = process_arguments(process.pid)
            .filter(|args| args.first().is_some_and(|name| !name.is_empty()))
            .unwrap_or_default();
        if process_stamp(process.pid, uid) != Some((stamp, parent)) {
            return Err(Rejection::ProcessGenerationMismatch);
        }
        let is_app_server = args.get(1).is_some_and(|arg| arg == "app-server");
        let (path, matched) = if is_app_server {
            let path = args
                .get(2)
                .filter(|arg| *arg == "--listen")
                .and_then(|_| args.get(3)?.to_str())
                .and_then(dedicated_codex_address);
            (path, &mut listener)
        } else {
            let path = codex_remote_socket(&args)?;
            if path.is_none() {
                ordinary_parents.push(parent);
                unreadable.extend(args.is_empty().then_some(parent));
            }
            (path, &mut client)
        };
        let Some(path) = path else {
            continue;
        };
        if Some(path) != expected.as_deref() {
            return Err(Rejection::ForegroundMismatch);
        }
        if let Some((previous, _, previous_parent)) = *matched {
            if !is_app_server
                || single_listener_args.take().as_ref() != Some(&args)
                || (previous != parent && previous_parent != process.pid)
            {
                return Err(Rejection::ForegroundMultiple);
            }
            if previous == parent {
                continue;
            }
        } else if is_app_server {
            single_listener_args = Some(args);
        }
        *matched = Some((process.pid, stamp, parent));
    }
    let same_parent = client.map(|tui| tui.2) == listener.map(|server| server.2);
    let pid = listener.filter(|_| same_parent).map(|server| server.0);
    if unreadable.iter().any(|&parent| Some(parent) != pid) {
        return Err(Rejection::ProcessUnavailable);
    }
    if client.is_none() && listener.is_none() {
        return if !ordinary_parents.is_empty() {
            Ok(None)
        } else {
            Err(Rejection::ForegroundEmpty)
        };
    }
    let path = expected.ok_or(Rejection::ForegroundMismatch)?;
    let directory = path.parent().ok_or(Rejection::ForegroundMismatch)?;
    for (candidate, is_directory) in [(directory, true), (path.as_path(), false)] {
        let metadata = if is_directory {
            tokio::fs::symlink_metadata(candidate).await
        } else {
            tokio::fs::metadata(candidate).await
        };
        match metadata {
            Ok(metadata) if is_directory && metadata.is_dir() => {}
            Ok(metadata) if !is_directory && metadata.file_type().is_socket() => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Err(Rejection::SocketMissing);
            }
            _ => return Err(Rejection::SocketPermissions),
        }
    }
    let (
        Some((tui, tui_generation, parent)),
        Some((process_id, process_generation, listener_parent)),
    ) = (client, listener)
    else {
        return Err(Rejection::ForegroundMismatch);
    };
    // Herdr may briefly label a direct hook or tool child as Codex.
    if parent != listener_parent
        || process_stamp(parent, uid).is_none()
        || ordinary_parents.iter().any(|parent| *parent != process_id)
    {
        return Err(Rejection::ForegroundMismatch);
    }
    Ok(Some((
        NativeSocket {
            path,
            process_id,
            process_generation,
            #[cfg(target_os = "macos")]
            identity: identity.clone(),
        },
        (tui, tui_generation),
    )))
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) async fn dedicated_codex_socket(
    terminal_socket: &Path,
    target: &TargetId,
    window_id: &str,
) -> Result<Option<(NativeSocket, ManagedForeground)>, NativeRouteRejection> {
    use NativeRouteRejection as Rejection;

    let Some(directory) = codex_launch_directory(window_id) else {
        return Ok(None);
    };
    match tokio::fs::symlink_metadata(&directory).await {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Ok(metadata) if metadata.is_dir() => {}
        _ => return Err(Rejection::SocketPermissions),
    }
    let identity = NativeSessionIdentity {
        target: target.clone(),
        binding: azami_plugin::SessionId(String::new()),
        agent_label: "codex".into(),
        id: String::new(),
    };
    let Some((socket, foreground)) =
        window_codex_socket(terminal_socket, &identity, window_id).await?
    else {
        return Err(Rejection::ForegroundMismatch);
    };
    let uid = worker_effective_uid().ok_or(Rejection::WorkerIdentityUnavailable)?;
    let (generation, guardian) =
        process_stamp(socket.process_id, uid).ok_or(Rejection::ProcessUnavailable)?;
    let guardian_args = process_arguments(guardian).ok_or(Rejection::ProcessUnavailable)?;
    if generation != socket.process_generation
        || guardian_args
            .get(1)
            .is_none_or(|arg| arg != "--azami-codex-guardian")
        || guardian_args.get(2).map(Path::new) != Some(directory.as_path())
    {
        return Err(Rejection::ForegroundMismatch);
    }
    Ok(Some((
        socket,
        ManagedForeground::from_launcher(foreground, &guardian_args),
    )))
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) fn codex_launch_directory(window_id: &str) -> Option<PathBuf> {
    let prefix = window_id.get(..32)?;
    (window_id.len() == 64 && window_id.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .then(|| Path::new("/tmp").join(format!("azami-codex-{prefix}")))
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) fn dedicated_codex_may_be_present(window_id: &str) -> bool {
    codex_launch_directory(window_id).is_some_and(|directory| {
        !std::fs::symlink_metadata(directory)
            .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
    })
}

/// Resolve the opt-in launch directory from the current pane before starting Codex.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub async fn codex_launch_directory_at(
    socket: &Path,
    pane: &str,
) -> Result<PathBuf, HostUnavailable> {
    let window = crate::observation::window_id_at(socket, &azami_plugin::TargetId(pane.into()))
        .await?
        .ok_or(HostUnavailable)?;
    codex_launch_directory(&window).ok_or(HostUnavailable)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn codex_remote_socket(
    arguments: &[std::ffi::OsString],
) -> Result<Option<&Path>, NativeRouteRejection> {
    let mut args = arguments.iter().skip(1).take_while(|arg| *arg != "--");
    let mut socket = None;
    while let Some(arg) = args.next() {
        let endpoint = if arg == "--remote" {
            args.next().and_then(|value| value.to_str())
        } else if let Some(value) = arg.as_encoded_bytes().strip_prefix(b"--remote=") {
            std::str::from_utf8(value).ok()
        } else {
            continue;
        };
        let path = endpoint
            .and_then(dedicated_codex_address)
            .ok_or(NativeRouteRejection::ForegroundMismatch)?;
        if socket.replace(path).is_some() {
            return Err(NativeRouteRejection::ForegroundMismatch);
        }
    }
    Ok(socket)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn dedicated_codex_address(address: &str) -> Option<&Path> {
    let path = Path::new(address.strip_prefix("unix://")?);
    (path.is_absolute()
        && path.file_name()? == "app.sock"
        && path
            .parent()?
            .file_name()?
            .to_str()?
            .starts_with("azami-codex-"))
    .then_some(path)
}

#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
tokio::task_local! {
    static CODEX_UNREADABLE_ARGV: Option<u32>;
}

#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
#[tokio::test]
async fn codex_launch_identity_survives_an_unavailable_endpoint() {
    use sha2::{Digest, Sha256};
    use std::{os::unix::fs::DirBuilderExt as _, process::Stdio};
    use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader};

    let fixture = tempfile::tempdir_in("/tmp").unwrap();
    let socket = fixture.path().join("herdr.sock");
    let herdr = tokio::net::UnixListener::bind(&socket).unwrap();
    let host = HerdrWorkerProvider::new(socket).host(None).unwrap();
    let identity = NativeSessionIdentity {
        target: azami_plugin::TargetId("pane".into()),
        binding: azami_plugin::SessionId("binding".into()),
        agent_label: "codex".into(),
        id: "session".into(),
    };
    let window = hex::encode(Sha256::digest(
        fixture.path().as_os_str().as_encoded_bytes(),
    ));
    let directory = codex_launch_directory(&window).unwrap();
    let path = directory.join("app.sock");
    let address = format!("unix://{}", path.display());

    // Use live child arguments and process generations, as a Herdr pane would.
    std::fs::write(
        fixture.path().join("app-server"),
        r#"
if [ -n "${LISTENER_CHILD:-}" ]; then
    printf '%s %d\n' "$LISTENER_CHILD" "$$"
    read -r unused
else
    exec 3<&0
    LISTENER_CHILD=exact /bin/sh "$0" "$@" <&3 &
    LISTENER_CHILD=different /bin/sh "$0" "$@" --different-args <&3 &
    /bin/sh -c 'printf "notification %d\n" "$$"; read -r unused' <&3 &
    wait
fi
"#,
    )
    .unwrap();
    let client = tokio::process::Command::new("/bin/sh")
        .args(["-c", "read -r unused", "codex", "--remote", &address])
        .stdin(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let foreign_client = tokio::process::Command::new("/bin/sh")
        .args([
            "-c",
            "read -r unused",
            "codex",
            "--remote=unix:///tmp/external-codex.sock",
        ])
        .stdin(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let launch_listener = || {
        let mut command = tokio::process::Command::new("/bin/sh");
        command
            .current_dir(fixture.path())
            .args(["app-server", "--listen", &address])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .kill_on_drop(true);
        command
    };
    let mut listener = launch_listener().spawn().unwrap();
    let mut unrelated = launch_listener()
        .env("LISTENER_CHILD", "unrelated")
        .spawn()
        .unwrap();
    let mut children = std::collections::BTreeMap::new();
    tokio::time::timeout(std::time::Duration::from_secs(2), async {
        let mut output = BufReader::new(listener.stdout.take().unwrap()).lines();
        for _ in 0..3 {
            let line = output.next_line().await.unwrap().unwrap();
            let (kind, pid) = line.split_once(' ').unwrap();
            children.insert(kind.to_owned(), pid.parse::<u32>().unwrap());
        }
        let output = BufReader::new(unrelated.stdout.take().unwrap())
            .lines()
            .next_line()
            .await
            .unwrap()
            .unwrap();
        assert_eq!(output, format!("unrelated {}", unrelated.id().unwrap()));
    })
    .await
    .unwrap();
    let inspect_with = |pids: Vec<u32>, unreadable: Option<u32>| {
        let (herdr, host, identity, window) = (&herdr, &host, &identity, &window);
        async move {
            tokio::time::timeout(std::time::Duration::from_secs(2), async {
            loop {
                let response = async {
                    let (stream, _) = herdr.accept().await.unwrap();
                    let mut stream = BufReader::new(stream);
                    let mut request = String::new();
                    stream.read_line(&mut request).await.unwrap();
                    let request: serde_json::Value = serde_json::from_str(&request).unwrap();
                    assert_eq!(request["method"], "pane.process_info");
                    let processes = pids.iter()
                        .map(|pid| json!({"pid": pid, "name": "codex"}))
                        .collect::<Vec<_>>();
                    let reply = json!({
                        "id": request["id"], "result": {"type": "pane_process_info", "process_info": {
                            "pane_id": "pane", "foreground_processes": processes
                        }}
                    });
                    stream.get_mut().write_all(format!("{reply}\n").as_bytes()).await.unwrap();
                };
                let observed = CODEX_UNREADABLE_ARGV.scope(
                    unreadable,
                    host.native_socket_for_window(identity, window),
                );
                tokio::pin!(observed);
                let result = tokio::select! {
                    result = &mut observed => result,
                    () = response => observed.await,
                };
                // Process arguments can be temporarily unavailable on macOS.
                if unreadable.is_some()
                    || result != Err(NativeRouteRejection::ProcessUnavailable)
                {
                    return result;
                }
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap()
        }
    };

    let inspect = |pids| inspect_with(pids, None);
    use NativeRouteRejection as Rejection;
    let dedicated = [client.id().unwrap(), listener.id().unwrap()];
    assert_eq!(
        inspect(dedicated.to_vec()).await,
        Err(Rejection::SocketMissing)
    );
    assert_eq!(
        inspect(vec![foreign_client.id().unwrap()]).await,
        Err(Rejection::ForegroundMismatch)
    );
    assert_eq!(inspect(vec![std::process::id()]).await, Ok(None));

    struct RemoveDirectory(PathBuf);
    impl Drop for RemoveDirectory {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(self.0.join("app.sock"));
            let _ = std::fs::remove_dir(&self.0);
        }
    }
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(&directory)
        .unwrap();
    let cleanup = RemoveDirectory(directory);
    let server = tokio::net::UnixListener::bind(&path).unwrap();
    let selected = inspect(dedicated.to_vec()).await.unwrap().unwrap();
    assert_eq!(selected.path, path);
    assert_eq!(selected.process_id, dedicated[1]);
    let [client, parent] = dedicated;
    let exact = children["exact"];
    let different = children["different"];
    // Herdr still labels the listener's notification child as Codex.
    let notification = children["notification"];
    for candidates in [
        vec![client, parent, notification],
        vec![notification, client, parent],
    ] {
        assert_eq!(
            inspect(candidates).await,
            Ok(Some(selected.clone())),
            "the same listener must remain observable while its notification child is held"
        );
    }
    assert_eq!(
        inspect(vec![client, parent, std::process::id()]).await,
        Err(Rejection::ForegroundMismatch),
        "an unrelated foreground candidate still conflicts"
    );
    let unrelated = unrelated.id().unwrap();
    let ordinary = std::process::id();
    for (candidates, unreadable) in [
        (vec![client, parent, unrelated], unrelated),
        (vec![client, parent], parent),
        (vec![ordinary], ordinary),
    ] {
        assert_eq!(
            inspect_with(candidates, Some(unreadable)).await,
            Err(Rejection::ProcessUnavailable)
        );
    }
    for candidates in [
        vec![client, parent, notification],
        vec![notification, client, parent],
    ] {
        assert_eq!(
            inspect_with(candidates, Some(notification)).await,
            Ok(Some(selected.clone())),
            "only the direct child's argv is unavailable"
        );
    }
    assert_eq!(
        inspect(vec![client, parent, unrelated]).await,
        Err(Rejection::ForegroundMultiple)
    );
    assert_eq!(
        inspect(vec![client, parent, different]).await,
        Err(Rejection::ForegroundMultiple)
    );
    for candidates in [vec![client, parent, exact], vec![client, exact, parent]] {
        assert_eq!(inspect(candidates).await, Ok(Some(selected.clone())));
    }
    assert_eq!(
        inspect(vec![client, exact, parent, unrelated]).await,
        Err(Rejection::ForegroundMultiple)
    );
    std::fs::remove_file(&path).unwrap();
    assert_eq!(
        inspect(dedicated.to_vec()).await,
        Err(Rejection::SocketMissing)
    );
    let reopened = tokio::net::UnixListener::bind(&path).unwrap();
    assert_eq!(inspect(dedicated.to_vec()).await, Ok(Some(selected)));
    drop((server, reopened, cleanup));
}

#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
#[test]
fn codex_distinguishes_an_explicit_remote_from_an_ordinary_launch() {
    let parse = |args: &[&str]| {
        codex_remote_socket(
            &args
                .iter()
                .map(std::ffi::OsString::from)
                .collect::<Vec<_>>(),
        )
        .map(|socket| socket.map(Path::to_owned))
    };
    assert_eq!(
        parse(&[
            "codex",
            "--remote",
            "unix:///tmp/azami-codex-one/app.sock",
            "resume",
            "thread"
        ]),
        Ok(Some(PathBuf::from("/tmp/azami-codex-one/app.sock")))
    );
    assert_eq!(
        parse(&["codex", "--remote=unix:///tmp/azami-codex-two/app.sock"]),
        Ok(Some(PathBuf::from("/tmp/azami-codex-two/app.sock")))
    );
    for args in [
        vec!["codex", "--no-daemon"],
        vec![
            "codex",
            "--",
            "--remote=unix:///tmp/azami-codex-one/app.sock",
        ],
    ] {
        assert_eq!(parse(&args), Ok(None));
    }
    for args in [
        vec!["codex", "--remote", "unix:///tmp/shared.sock"],
        vec!["codex", "--remote=ws://127.0.0.1:9090"],
        vec!["codex", "--remote"],
        vec!["codex", "--remote="],
        vec![
            "codex",
            "--remote=unix:///tmp/azami-codex-one/app.sock",
            "--remote=unix:///tmp/azami-codex-two/app.sock",
        ],
    ] {
        assert_eq!(parse(&args), Err(NativeRouteRejection::ForegroundMismatch));
    }
}

#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
fn verify_claude_registry(
    config: &Path,
    pid: u32,
    socket: &Path,
    expected_session: &str,
) -> Result<(), NativeRouteRejection> {
    use azami_plugin::claude_process::{read_claude_registration, verify_registered_socket};
    use std::os::unix::fs::MetadataExt as _;
    let uid = std::fs::symlink_metadata(socket)
        .map_err(|_| NativeRouteRejection::ObservationUnavailable)?
        .uid();
    let (registration, modified) = read_claude_registration(config, pid, uid)?;
    verify_registered_socket(&registration, modified, socket, uid)?;
    if registration.session_id != expected_session {
        return Err(NativeRouteRejection::AgentSessionMismatch);
    }
    Ok(())
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[derive(PartialEq)]
struct ClaudeForeground {
    pid: u32,
    generation: std::num::NonZeroU64,
    path: Option<PathBuf>,
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) struct ClaudeObservation {
    pub(crate) identity: NativeSessionIdentity,
    pub(crate) conversation: ProcessConversation,
    foreground: ClaudeForeground,
    pub(crate) continuity_only: bool,
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
impl ClaudeObservation {
    fn socket(self) -> Result<NativeSocket, NativeRouteRejection> {
        if self.continuity_only {
            return Err(NativeRouteRejection::SocketMissing);
        }
        Ok(NativeSocket {
            path: self
                .foreground
                .path
                .ok_or(NativeRouteRejection::SocketMissing)?,
            process_id: self.foreground.pid,
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            process_generation: self.foreground.generation,
            #[cfg(target_os = "macos")]
            identity: self.identity,
        })
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) async fn resolve_claude(
    herdr: &Path,
    target: &azami_plugin::TargetId,
    probe: Option<ClaudeSessionProbe>,
) -> Result<ClaudeObservation, NativeRouteRejection> {
    let probe = probe.ok_or(NativeRouteRejection::ObservationUnavailable)?;
    let foreground = || -> HostFuture<'_, _> {
        Box::pin(crate::observation::foreground_processes(herdr, target))
    };
    Ok(claude_observation(target, probe(&foreground).await?))
}

#[cfg(all(test, target_os = "macos"))]
async fn resolve_claude_at(
    herdr: &Path,
    target: &TargetId,
    root: &Path,
    process_config: impl FnOnce(u32) -> Option<PathBuf> + Send + 'static,
) -> Result<ClaudeObservation, NativeRouteRejection> {
    let observed = azami_plugin::claude_process::qualify_foreground(
        || crate::observation::foreground_processes(herdr, target),
        root,
        process_config,
    )
    .await?;
    Ok(claude_observation(target, observed))
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn claude_observation(target: &TargetId, observed: ObservedConversation) -> ClaudeObservation {
    let registered = observed.registered;
    let conversation = registered.conversation;
    ClaudeObservation {
        identity: crate::observation::claude_identity(target, conversation.session_id.clone()),
        foreground: ClaudeForeground {
            pid: conversation.pid,
            generation: conversation.generation,
            path: registered.socket,
        },
        conversation,
        continuity_only: observed.continuity_only,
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
        Box::pin(async move {
            crate::observation::wait_for_session(&self.socket_path(), target, agent, session).await
        })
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

    fn seed_recorded_windows(&self, recorded: Vec<azami_plugin::worker::RecordedWindow>) {
        *self.recorded.lock().expect("recorded windows") = recorded;
    }

    fn observe_qualified(
        &self,
        qualifier: Option<Box<dyn PaneQualifier>>,
    ) -> HostFuture<'_, Result<ObservationSubscription, HostUnavailable>> {
        Box::pin(async move {
            let recorded = self.recorded.lock().expect("recorded windows").clone();
            let observed = crate::observation::observe_qualified(
                self.observation_socket(),
                Arc::clone(&self.refresh),
                (
                    qualifier,
                    self.owned.get().cloned(),
                    self.codex_thread,
                    self.foreground_session,
                    self.claude_session,
                ),
                recorded,
                self.observation.clone(),
            )
            .await?;
            // Only the first view needs them: a seat that moved since has a newer window.
            self.recorded.lock().expect("recorded windows").clear();
            Ok(observed)
        })
    }

    fn pane_at<'a>(
        &'a self,
        target: &'a TargetId,
    ) -> HostFuture<'a, Result<Option<PaneObservation>, HostUnavailable>> {
        Box::pin(async move {
            let socket = self.socket_path();
            let mut pane = crate::observation::raw_pane_at(&socket, target).await?;
            if let Some(pane) = &mut pane {
                crate::observation::qualify_dedicated_codex(
                    &socket,
                    pane,
                    self.codex_thread,
                    crate::observation::snapshot_deadline(),
                )
                .await;
            }
            Ok(pane)
        })
    }

    fn inventory<'a>(
        &'a self,
        target: Option<&'a TargetId>,
    ) -> HostFuture<'a, Result<TerminalInventory, HostUnavailable>> {
        Box::pin(async move {
            crate::observation::inventory(&self.socket_path(), target, self.codex_thread).await
        })
    }

    fn stamped_foreground<'a>(
        &'a self,
        target: &'a TargetId,
        uid: u32,
    ) -> HostFuture<'a, Result<StampedForeground, NativeRouteRejection>> {
        Box::pin(async move {
            crate::observation::stamped_foreground(&self.socket_path(), target, uid).await
        })
    }
}

#[cfg(test)]
mod tests {
    use std::{num::NonZeroU64, time::Duration};

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    use azami_plugin::claude_process::{
        ReceiptHookCaller, read_claude_registration, receipt_hook_caller,
    };
    use azami_plugin::{SessionId, TargetId};

    use super::*;

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    const CLAUDE_FIXTURE_CHILD: &str = "AZAMI_TEST_HERDR_CLAUDE_CHILD";

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn claude_fixture_child() {
        use std::io::Write as _;

        if std::env::var_os(CLAUDE_FIXTURE_CHILD).is_some() {
            println!("Claude fixture ready");
            std::io::stdout().flush().unwrap();
            // Keep the child (and its environment) available until the parent
            // closes the pipe after checking it.
            assert_eq!(std::io::stdin().read_line(&mut String::new()).unwrap(), 0);
        }
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn spawn_claude_fixture(config: &Path) -> std::process::Child {
        use std::io::{BufRead as _, BufReader};
        use std::process::{Command, Stdio};

        // macOS SIP can hide the environment of a system shell from sysctl.
        // Use this user-built executable to exercise the real process lookup.
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "worker::tests::claude_fixture_child",
                "--nocapture",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .env_clear()
            .env(CLAUDE_FIXTURE_CHILD, "1")
            .env("CLAUDE_CONFIG_DIR", config)
            .env("CLAUDE_CODE_SESSION_ID", "old-session")
            .spawn()
            .unwrap();
        assert!(
            BufReader::new(child.stdout.as_mut().unwrap())
                .lines()
                .any(|line| line.unwrap() == "Claude fixture ready")
        );
        child
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn claude_conversation_proof_cannot_take_a_session_from_another_profile() {
        let directory = tempfile::tempdir_in("/tmp").unwrap();
        let foreground_config = directory.path().join("foreground");
        let child_config = directory.path().join("child");
        let mut foreground = spawn_claude_fixture(&foreground_config);
        let mut child = spawn_claude_fixture(&child_config);
        let uid = worker_effective_uid().unwrap();
        let register = |config: &Path, pid, session_id| {
            let sessions = config.join("sessions");
            std::fs::create_dir_all(&sessions).unwrap();
            std::fs::write(
                sessions.join(format!("{pid}.json")),
                json!({"pid": pid, "sessionId": session_id}).to_string(),
            )
            .unwrap();
            let generation = process_stamp(pid, uid).unwrap().0;
            read_claude_registration(config, pid, uid)
                .unwrap()
                .0
                .conversation(generation)
        };
        let owner = register(&foreground_config, foreground.id(), "original");
        let different = register(&child_config, child.id(), "child");
        assert!(owner.still_registered(&foreground_config, uid));
        assert!(!different.still_registered(&foreground_config, uid));
        let reported_child = ProcessConversation {
            session_id: different.session_id,
            ..owner.clone()
        };
        assert!(!reported_child.still_registered(&foreground_config, uid));
        assert!(
            register(&foreground_config, foreground.id(), "replacement")
                .still_registered(&foreground_config, uid)
        );
        assert!(!owner.still_registered(&foreground_config, uid));
        for process in [&mut foreground, &mut child] {
            drop(process.stdin.take());
            assert!(process.wait().unwrap().success());
        }
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn reads_the_target_process_config_directory() {
        let dir = tempfile::tempdir_in("/tmp").unwrap();
        let config = dir.path().join("Claude test config");
        let mut child = spawn_claude_fixture(&config);
        let result = azami_plugin::claude_process::claude_process_config(child.id());
        drop(child.stdin.take());
        assert!(child.wait().unwrap().success());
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
    async fn macos_socket_accepts_a_unique_session_among_seven_other_processes() {
        for change_helpers in [false, true] {
            assert!(
                macos_foreground_fixture(&[0o600], change_helpers, &["native-session"], false)
                    .await
                    .is_ok()
            );
        }
    }

    #[cfg(target_os = "macos")]
    #[tokio::test]
    async fn macos_socket_distinguishes_missing_and_multiple_candidates() {
        for (modes, reason) in [
            (&[][..], NativeRouteRejection::SocketMissing),
            (
                &[0o600, 0o600][..],
                NativeRouteRejection::ForegroundMultiple,
            ),
        ] {
            assert_eq!(
                macos_foreground_fixture(modes, false, &["native-session"], false).await,
                Err(reason)
            );
        }
    }

    #[cfg(target_os = "macos")]
    #[tokio::test]
    async fn macos_socket_rejects_invalid_permissions_alongside_a_valid_candidate() {
        assert_eq!(
            macos_foreground_fixture(&[0o600, 0o660], false, &["native-session"], false).await,
            Err(NativeRouteRejection::SocketPermissions)
        );
    }

    #[cfg(target_os = "macos")]
    #[tokio::test]
    async fn macos_socket_uses_the_registry_when_herdr_is_stale() {
        let socket = macos_foreground_fixture(&[0o600], false, &["replacement-session"], false)
            .await
            .unwrap();
        assert_eq!(socket.identity.id, "replacement-session");
    }

    #[cfg(target_os = "macos")]
    #[tokio::test]
    async fn macos_reconciliation_returns_to_a_without_lifecycle_hints() {
        let socket = macos_foreground_fixture(&[0o600], false, &["A", "B", "A"], false)
            .await
            .unwrap();
        assert_eq!(socket.identity.id, "A");
    }

    #[cfg(target_os = "macos")]
    #[tokio::test]
    async fn macos_socket_outage_preserves_only_the_matching_registration() {
        macos_foreground_fixture(&[0o600], false, &["A"], true)
            .await
            .unwrap();
    }

    #[cfg(target_os = "macos")]
    async fn macos_foreground_fixture(
        socket_modes: &[u32],
        change_helpers: bool,
        registrations: &[&str],
        close_socket: bool,
    ) -> Result<NativeSocket, NativeRouteRejection> {
        use proc_pidinfo::{ProcBSDInfo, proc_pidinfo_self};
        use std::{fs, os::unix::fs::PermissionsExt};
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
        let offline_path = root.join("offline.sock");
        let _offline = close_socket.then(|| {
            let offline = bind_without_listening(&offline_path);
            fs::set_permissions(&offline_path, fs::Permissions::from_mode(0o600)).unwrap();
            offline
        });
        let registry = directory.path().join("sessions");
        fs::create_dir(&registry).unwrap();
        fs::set_permissions(&registry, fs::Permissions::from_mode(0o700)).unwrap();
        // Synthetic helpers must stay outside the OS PID range. Another
        // parallel test can register a real Claude process with a nearby PID.
        let extra_pid = u32::MAX - 7;
        let sockets = [pid, extra_pid]
            .into_iter()
            .zip(socket_modes.iter().copied())
            .map(|(id, mode)| {
                let path = root.join(format!("{id}.sock"));
                let listener = UnixListener::bind(&path).unwrap();
                fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
                listener
            })
            .collect::<Vec<_>>();
        let agent_info = proc_pidinfo_self::<ProcBSDInfo>().unwrap().unwrap();
        let target = TargetId("pane".into());
        let serve = async {
            let mut observations = 0;
            loop {
                let (connection, _) = herdr.accept().await.unwrap();
                let mut stream = BufReader::new(connection);
                let mut line = String::new();
                stream.read_line(&mut line).await.unwrap();
                let request: serde_json::Value = serde_json::from_str(&line).unwrap();
                let result = match request["method"].as_str().unwrap() {
                    "pane.process_info" => {
                        let helpers = if change_helpers && observations > 0 {
                            &["node", "rust-analyzer"][..]
                        } else {
                            &[
                                "caffeinate",
                                "node",
                                "node",
                                "node",
                                "node",
                                "sh",
                                "rust-analyzer",
                            ][..]
                        };
                        observations += 1;
                        let mut processes = vec![serde_json::json!({
                            "pid": pid, "name": std::ffi::CStr::from_bytes_until_nul(&agent_info.pbi_comm.map(|byte| byte.to_ne_bytes()[0])).unwrap().to_str().unwrap()
                        })];
                        processes.extend(helpers.iter().enumerate().map(|(index, name)| {
                            serde_json::json!({"pid": extra_pid + u32::try_from(index).unwrap(), "name": name})
                        }));
                        serde_json::json!({
                            "type": "pane_process_info",
                            "process_info": {"pane_id": "pane", "foreground_processes": processes}
                        })
                    }
                    "session.snapshot" => serde_json::json!({
                        "type": "session_snapshot",
                        "snapshot": {
                            "panes": [{"pane_id": "pane", "workspace_id": "work", "tab_id": "tab", "label": "Claude"}],
                            "tabs": [], "workspaces": []
                        }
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
        let selected = tokio::time::timeout(Duration::from_secs(4), async {
            tokio::select! {
                value = async {
                    let mut selected = None;
                    for registered_session in registrations {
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

                        let config = directory.path().to_path_buf();
                        let seen = resolve_claude_at(&herdr_path, &target, &root, move |_| Some(config)).await?.socket()?;
                        assert_eq!(&seen.identity.id, registered_session);
                        if let Some(prior) = &selected {
                            let prior: &NativeSocket = prior;
                            assert_eq!(seen.process_generation, prior.process_generation);
                            assert_eq!(seen.path, prior.path);
                        }
                        selected = Some(seen);
                    }
                    let selected = selected.expect("fixture has a registration");
                    if close_socket {
                        // Prebind before registration so its socket timestamp remains valid.
                        fs::rename(&offline_path, &path).unwrap();
                        let config = directory.path().to_path_buf();
                        let observed = resolve_claude_at(&herdr_path, &target, &root, move |_| Some(config)).await?;
                        assert_eq!(observed.identity, selected.identity);
                        assert_eq!(observed.foreground.generation, selected.process_generation);
                        assert!(observed.continuity_only);
                        assert_eq!(observed.socket(), Err(NativeRouteRejection::SocketMissing));
                    }
                    Ok::<_, NativeRouteRejection>(selected)
                } => value,
                () = serve => unreachable!(),
            }
        }).await.unwrap()?;
        drop(sockets);
        assert_eq!(selected.process_id, pid);
        assert_eq!(selected.path, path);
        Ok(selected)
    }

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
        let _main_listener = UnixListener::bind(&main).unwrap();
        assert_eq!(resolve(None), Ok(main.clone()));
        std::fs::write(&default, "").unwrap();
        assert_eq!(resolve(None), Ok(main.clone()));
        std::fs::remove_file(&default).unwrap();
        let explicit = directory.join("custom.sock");
        assert_eq!(resolve(Some(&explicit)), Ok(explicit.clone()));

        let _default_listener = UnixListener::bind(&default).unwrap();
        assert_eq!(resolve(None), Ok(default.clone()));

        std::fs::remove_file(&default).unwrap();
        let _refused_default = bind_without_listening(&default);
        assert_eq!(resolve(None), Ok(main.clone()));
        std::fs::remove_file(&main).unwrap();
        let _refused_main = bind_without_listening(&main);
        assert_eq!(resolve(None), Ok(default));
    }

    // A concurrent spawn can inherit the listener before close-on-exec is
    // set. Bind without listening so refusal does not depend on FD cleanup.
    fn bind_without_listening(path: &Path) -> std::os::fd::OwnedFd {
        use rustix::net::{AddressFamily, SocketAddrUnix, SocketType, bind, socket};

        let endpoint = socket(AddressFamily::UNIX, SocketType::STREAM, None).unwrap();
        bind(&endpoint, &SocketAddrUnix::new(path).unwrap()).unwrap();
        endpoint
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
            host.submit_to_window(request(Instant::now() + Duration::from_secs(5)), "window")
                .await,
            SubmissionOutcome::Unavailable
        );
        assert_eq!(
            host.submit(request(Instant::now())).await,
            SubmissionOutcome::DefinitiveNonSubmission(NonSubmissionReason::DeadlineExpired)
        );
    }
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn a_prompt_hook_registration_remains_verifiable_after_the_socket_is_gone() {
        use std::os::unix::fs::PermissionsExt as _;

        let directory = tempfile::tempdir_in("/tmp").unwrap();
        let sessions = directory.path().join("sessions");
        std::fs::create_dir(&sessions).unwrap();
        std::fs::set_permissions(&sessions, std::fs::Permissions::from_mode(0o700)).unwrap();
        let mut child = spawn_claude_fixture(directory.path());
        let socket = directory.path().join("delivery.sock");
        let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
        std::fs::write(
        sessions.join(format!("{}.json", child.id())),
            serde_json::json!({"pid":child.id(),"sessionId":"observed","messagingSocketPath":socket})
                .to_string(),
        )
        .unwrap();
        drop(listener);
        std::fs::remove_file(&socket).unwrap();
        let accepted = receipt_hook_caller(child.id(), "observed");
        let wrong_session = receipt_hook_caller(child.id(), "unrelated");
        drop(child.stdin.take());
        assert!(child.wait().unwrap().success());
        assert_eq!(accepted, ReceiptHookCaller::Claude(true));
        assert_eq!(wrong_session, ReceiptHookCaller::Claude(false));
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn receipt_ancestry_fixture_child() {
        use std::io::Write as _;
        use std::process::{Command, Stdio};

        let Some(position) = std::env::var_os("AZAMI_TEST_HERDR_RECEIPT_POSITION") else {
            return;
        };
        let root = std::env::var_os("CLAUDE_CONFIG_DIR").unwrap();
        let pid = std::process::id();
        let record = Path::new(&root)
            .join("sessions")
            .join(format!("{pid}.json"));
        if let Some(inner) = std::env::var_os("AZAMI_TEST_HERDR_RECEIPT_INNER") {
            if position == "outer" || position == "outer-only" {
                std::fs::write(
                    &record,
                    serde_json::json!({"pid": pid, "sessionId": "claude-session"}).to_string(),
                )
                .unwrap();
            }
            assert!(
                Command::new(inner)
                    .args([
                        "--exact",
                        "worker::tests::receipt_ancestry_fixture_child",
                        "--nocapture"
                    ])
                    .env_remove("AZAMI_TEST_HERDR_RECEIPT_INNER")
                    .stdin(Stdio::inherit())
                    .stdout(Stdio::inherit())
                    .status()
                    .unwrap()
                    .success()
            );
        } else {
            if position == "inner" {
                std::fs::write(
                    &record,
                    serde_json::json!({"pid": pid, "sessionId": "claude-session"}).to_string(),
                )
                .unwrap();
            } else if position == "outer-only" {
                std::fs::write(&record, "{").unwrap();
            }
            println!("receipt-fixture={pid}");
            std::io::stdout().flush().unwrap();
            assert_eq!(std::io::stdin().read_line(&mut String::new()).unwrap(), 0);
        }
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test]
    async fn unmarked_receipt_callers_use_the_nearest_agent_in_either_nesting_order() {
        use std::{
            os::unix::fs::{DirBuilderExt as _, symlink},
            process::Stdio,
        };

        use tokio::io::{AsyncBufReadExt as _, BufReader};

        let directory = tempfile::tempdir().unwrap();
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(directory.path().join("sessions"))
            .unwrap();
        let executable = std::env::current_exe().unwrap();
        let codex = directory.path().join("codex");
        let claude = directory.path().join("claude");
        symlink(&executable, &codex).unwrap();
        symlink(&executable, &claude).unwrap();
        for (position, outer, inner, expected) in [
            (
                "outer",
                executable.as_path(),
                codex.as_path(),
                ReceiptHookCaller::Codex,
            ),
            (
                "inner",
                codex.as_path(),
                claude.as_path(),
                ReceiptHookCaller::Claude(true),
            ),
            (
                "unregistered",
                codex.as_path(),
                claude.as_path(),
                ReceiptHookCaller::Unknown,
            ),
            (
                "outer-only",
                claude.as_path(),
                claude.as_path(),
                ReceiptHookCaller::Unknown,
            ),
        ] {
            let mut process = tokio::process::Command::new(outer)
                .env("CLAUDE_CONFIG_DIR", directory.path())
                .env("AZAMI_TEST_HERDR_RECEIPT_POSITION", position)
                .env("AZAMI_TEST_HERDR_RECEIPT_INNER", inner)
                .args([
                    "--exact",
                    "worker::tests::receipt_ancestry_fixture_child",
                    "--nocapture",
                ])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .kill_on_drop(true)
                .spawn()
                .unwrap();
            let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
            let mut output = BufReader::new(process.stdout.take().unwrap()).lines();
            let pid = tokio::time::timeout_at(deadline, async {
                while let Some(line) = output.next_line().await.unwrap() {
                    if let Some(pid) = line.trim().strip_prefix("receipt-fixture=") {
                        return pid.parse::<u32>().unwrap();
                    }
                }
                panic!("the inner fixture exited before reporting its PID");
            })
            .await
            .expect("the inner fixture did not report its PID before the deadline");
            let matching = receipt_hook_caller(pid, "claude-session");
            let unrelated = receipt_hook_caller(pid, "unrelated");
            drop(process.stdin.take());
            assert!(
                tokio::time::timeout_at(deadline, process.wait())
                    .await
                    .expect("the Receipt fixture did not exit before the deadline")
                    .unwrap()
                    .success()
            );
            assert_eq!(matching, expected);
            assert_eq!(
                unrelated,
                match expected {
                    ReceiptHookCaller::Claude(_) => ReceiptHookCaller::Claude(false),
                    other => other,
                }
            );
        }
    }
}
