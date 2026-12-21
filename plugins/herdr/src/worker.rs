#[cfg(target_os = "macos")]
use azami_plugin::claude_process::macos_process_generation;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use azami_plugin::claude_process::{
    ProcessConversation, claude_process_config, claude_process_environment, process_arguments,
    process_stamp, read_claude_registration, verify_claude_peer, verify_registered_socket,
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

#[cfg(any(target_os = "linux", target_os = "macos"))]
use azami_plugin::worker::{ClaudeHookCaller, ForegroundClaudePrompt, NativeRouteRejection};
use azami_plugin::worker::{NativeSessionIdentity, NativeSocket, ReceiptSessionMatch};
use azami_plugin::{
    HandoffEvidence, HostFuture, HostUnavailable, NonSubmissionReason, ObservationSubscription,
    ProviderSettings, Submission, SubmissionOutcome, WorkerHost, WorkerProvider,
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
            launches: Arc::default(),
            codex_thread: None,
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
        None => Ok(select_default_socket(&unnamed)),
    }
}

fn select_default_socket(unnamed: &Path) -> PathBuf {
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
            && connect_socket(&main).is_ok()
        {
            return main;
        }
    }
    unnamed.to_owned()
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

/// A local Herdr host observing its selected session.
pub struct HerdrWorkerHost {
    socket: Mutex<Arc<PathBuf>>,
    default_socket: Option<PathBuf>,
    launches: Arc<crate::observation::ClaudeLaunches>,
    codex_thread: Option<CodexThreadProbe>,
}

impl HerdrWorkerHost {
    /// Use the application's existing Codex App Server client for window observations.
    #[must_use]
    pub fn with_codex_thread_probe(mut self, probe: CodexThreadProbe) -> Self {
        self.codex_thread = Some(probe);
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

    /// Resolve one selected target for a Member command.
    ///
    /// # Errors
    /// Returns an error if the provider observation cannot be read.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub async fn member_session(
        &self,
        target: &azami_plugin::TargetId,
        caller: Option<&str>,
    ) -> Result<Option<azami_plugin::SessionId>, HostUnavailable> {
        let caller =
            caller.map(|id| crate::observation::claude_identity(target, id.to_owned()).binding);
        self.member_binding_at(target, caller.as_ref()).await
    }
    /// Compare a Claude Code caller session with a Herdr observation binding.
    pub fn matches_claude_session(binding: &azami_plugin::SessionId, session: &str) -> bool {
        crate::observation::matches_claude_session(binding, session)
    }
}

fn no_input(reason: NonSubmissionReason) -> SubmissionOutcome {
    SubmissionOutcome::DefinitiveNonSubmission(reason)
}

fn handed_off() -> SubmissionOutcome {
    SubmissionOutcome::ConfirmedHandoff(HandoffEvidence {
        receipt_id: None,
        observed_at: None,
    })
}

impl WorkerHost for HerdrWorkerHost {
    fn observe(&self) -> HostFuture<'_, Result<ObservationSubscription, HostUnavailable>> {
        Box::pin(crate::observation::observe_with_launches(
            self.observation_socket(),
            Arc::clone(&self.launches),
            self.codex_thread,
        ))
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
                self.codex_thread,
            )
            .await?
            .and_then(|pane| pane.session.map(|session| session.id)))
        })
    }

    fn native_sessions(
        &self,
    ) -> HostFuture<'_, Result<Vec<NativeSessionIdentity>, HostUnavailable>> {
        Box::pin(async move { crate::observation::native_sessions(&self.socket_path()).await })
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
            crate::observation::native_sessions_at(&self.socket_path(), target, self.codex_thread)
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
            )
            .await?;
            if sessions.as_slice() != std::slice::from_ref(identity) {
                return Err(HostUnavailable);
            }
            Ok(processes
                .iter()
                .any(|agent| agent.pid != 0 && agent.name == identity.agent_label))
        })
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn native_socket_for_window<'a>(
        &'a self,
        identity: &'a NativeSessionIdentity,
        window_id: &'a str,
    ) -> HostFuture<'a, Result<Option<NativeSocket>, NativeRouteRejection>> {
        Box::pin(async move {
            window_codex_socket(&self.socket_path(), identity, window_id, false).await
        })
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn capture_claude_hook_caller<'a>(
        &'a self,
        session: &'a str,
        peer_pid: u32,
    ) -> HostFuture<'a, Result<Option<ClaudeHookCaller>, HostUnavailable>> {
        Box::pin(capture_hook_ancestry(peer_pid, session))
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    fn record_claude_clear_end(&self, session: &str, caller: &ClaudeHookCaller) {
        self.launches.end_for_clear(session, &caller.ancestry);
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    fn record_claude_clear<'a>(
        &'a self,
        session: &'a str,
        caller: &'a ClaudeHookCaller,
    ) -> HostFuture<'a, Result<(), HostUnavailable>> {
        Box::pin(async move {
            loop {
                let sessions = self.native_sessions().await?;
                let mut matches = sessions
                    .iter()
                    .filter(|identity| identity.agent_label == "claude" && identity.id == session);
                if let Some(identity) = matches.next() {
                    if matches.next().is_some() {
                        return Ok(());
                    }
                    if let Ok(observed) =
                        resolve_claude(&self.socket_path(), &identity.target).await
                    {
                        if let Some(prompt) =
                            observed.into_verified_prompt(&caller.ancestry, session)
                        {
                            self.launches
                                .record_clear(crate::observation::ClaudeLaunch {
                                    target: prompt.identity.target,
                                    binding: prompt.identity.binding,
                                    process: (prompt.process_id, prompt.process_generation),
                                    transcript: None,
                                });
                            self.launches.refresh();
                        }
                        return Ok(());
                    }
                }
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
        })
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    fn verify_foreground_claude_prompt<'a>(
        &'a self,
        session: &'a str,
        caller: &'a ClaudeHookCaller,
    ) -> HostFuture<'a, Result<Option<ForegroundClaudePrompt>, HostUnavailable>> {
        Box::pin(async move {
            loop {
                let sessions = self.native_sessions().await.unwrap_or_default();
                let mut matches = sessions
                    .iter()
                    .filter(|identity| identity.agent_label == "claude" && identity.id == session);
                if let Some(identity) = matches.next() {
                    if matches.next().is_some() {
                        return Ok(None);
                    }
                    if let Ok(observed) =
                        resolve_claude(&self.socket_path(), &identity.target).await
                        && !observed.continuity_only
                    {
                        let Some(mut prompt) =
                            observed.into_verified_prompt(&caller.ancestry, session)
                        else {
                            return Ok(None);
                        };
                        let history = self.launches.history();
                        let clear = self.launches.clear_anchor(&prompt);
                        if let Some((anchor, target)) =
                            resolve_continuation_anchor(&prompt, &history, clear).await?
                            && let Some(source) = anchor.transcript
                        {
                            prompt.anchor_target = anchor.target;
                            prompt.anchor_binding = anchor.binding;
                            prompt.anchor_process = anchor.process;
                            prompt.anchor_transcript = Some(source.id);
                            prompt.transcript = Some(target.id);
                            self.launches.refresh();
                            return Ok(Some(prompt));
                        }
                    }
                }
                // The Worker bounds this call. Retain the original ancestry
                // while the foreground identity and native registration settle.
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
        })
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn confirm_foreground_claude_prompt<'a>(
        &'a self,
        prompt: &'a ForegroundClaudePrompt,
    ) -> HostFuture<'a, Result<bool, HostUnavailable>> {
        Box::pin(async move {
            let Ok(observed) = resolve_claude(&self.socket_path(), &prompt.identity.target).await
            else {
                return Ok(false);
            };
            self.launches.refresh();
            if observed.identity != prompt.identity
                || observed.generation() != (prompt.process_id, prompt.process_generation)
                || observed.continuity_only
                || observed.version.as_deref() != Some("2.1.348")
            {
                return Ok(false);
            }
            let process = observed.generation();
            let session = prompt.identity.id.clone();
            let transcript =
                tokio::task::spawn_blocking(move || observed_claude_transcript(process, &session))
                    .await
                    .map_err(|_| HostUnavailable)?;
            Ok(transcript.is_some_and(|transcript| Some(transcript.id) == prompt.transcript))
        })
    }

    fn receipt_session_match<'a>(
        &'a self,
        session_id: &'a str,
        agent: Option<&'a str>,
    ) -> HostFuture<'a, Result<ReceiptSessionMatch, HostUnavailable>> {
        Box::pin(async move {
            crate::observation::receipt_snapshot_match(&self.socket_path(), session_id, agent).await
        })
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

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn native_socket_diagnostic<'a>(
        &'a self,
        target: &'a azami_plugin::TargetId,
    ) -> HostFuture<'a, Result<NativeSocket, NativeRouteRejection>> {
        Box::pin(async move { resolve_claude(&self.socket_path(), target).await?.socket() })
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn native_socket_with_identity<'a>(
        &'a self,
        target: &'a azami_plugin::TargetId,
    ) -> HostFuture<'a, Result<(NativeSocket, NativeSessionIdentity), NativeRouteRejection>> {
        Box::pin(async move {
            let observed = resolve_claude(&self.socket_path(), target).await?;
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
    fn supports_seating_notice(&self) -> bool {
        true
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn submit_seating_notice<'a>(
        &'a self,
        target: &'a azami_plugin::TargetId,
        window_id: &'a str,
        notice: &'a str,
        deadline: Instant,
    ) -> HostFuture<'a, SubmissionOutcome> {
        Box::pin(async move {
            use crate::observation::{SeatingNoticeWait, check_seating_screen, fresh_window_at};

            let socket = self.socket_path();
            let same_fresh_window = async || {
                if fresh_window_at(&socket, target)
                    .await
                    .ok()
                    .flatten()
                    .as_deref()
                    == Some(window_id)
                {
                    Ok(())
                } else {
                    Err(SeatingNoticeWait::WindowOrConversationChanged)
                }
            };
            let ready = async {
                let foreground = crate::observation::foreground_processes(&socket, target)
                    .await
                    .map_err(|_| SeatingNoticeWait::WindowOrConversationChanged)?;
                if !matches!(foreground.as_slice(), [agent] if agent.pid != 0 && agent.name == "codex")
                {
                    return Err(SeatingNoticeWait::WindowOrConversationChanged);
                }
                same_fresh_window().await?;
                check_seating_screen(&socket, target).await?;
                same_fresh_window().await
            };
            if let Err(reason) = tokio::time::timeout_at(deadline.into(), ready)
                .await
                .unwrap_or(Err(SeatingNoticeWait::ScreenUnavailable))
            {
                if reason == SeatingNoticeWait::WindowOrConversationChanged {
                    // A conversation can appear after the Server selected the
                    // empty window. Let the observation stream reconcile it
                    // now rather than waiting for the quiet refresh.
                    self.launches.refresh();
                }

                use std::io::Write as _;

                let _ = writeln!(
                    std::io::stderr().lock(),
                    "{}",
                    json!({
                        "event": "seating_notice_waiting",
                        "pane_id": target.0,
                        "reason": reason.to_string(),
                        "next": "Send your first message in that window to continue seating."
                    })
                );
                return SubmissionOutcome::Unavailable;
            }
            match crate::observation::seating_prompt_before(
                &socket,
                deadline.into(),
                json!({"target": target.0, "text": notice}),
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

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn claude_hook_session_marker<'a>(
    entries: impl IntoIterator<Item = &'a [u8]>,
    session: &str,
) -> bool {
    let mut markers = entries
        .into_iter()
        .filter_map(|entry| entry.strip_prefix(b"CLAUDE_CODE_SESSION_ID="));
    markers.next() == Some(session.as_bytes()) && markers.next().is_none()
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
async fn capture_hook_ancestry(
    peer_pid: u32,
    session: &str,
) -> Result<Option<ClaudeHookCaller>, HostUnavailable> {
    let session = session.to_owned();
    tokio::task::spawn_blocking(move || {
        let uid = worker_effective_uid()?;
        let (start, _) = process_stamp(peer_pid, uid)?;
        if claude_process_environment(peer_pid, |entries| {
            claude_hook_session_marker(entries, &session)
        }) != Some(true)
        {
            return None;
        }
        let mut pid = peer_pid;
        let mut ancestry = Vec::new();
        for _ in 0..8 {
            if pid <= 1 {
                break;
            }
            let Some((generation, parent)) = process_stamp(pid, uid) else {
                break;
            };
            ancestry.push((pid, generation));
            pid = parent;
        }
        (ancestry.first() == Some(&(peer_pid, start))
            && process_stamp(peer_pid, uid).map(|(generation, _)| generation) == Some(start))
        .then_some(ClaudeHookCaller { ancestry })
    })
    .await
    .map_err(|_| HostUnavailable)
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
async fn resolve_continuation_anchor(
    prompt: &ForegroundClaudePrompt,
    history: &[crate::observation::ClaudeLaunch],
    clear: Option<crate::observation::ClaudeLaunch>,
) -> Result<Option<(crate::observation::ClaudeLaunch, ClaudeTranscript)>, HostUnavailable> {
    let prompt = prompt.clone();
    let history = history.to_vec();
    tokio::task::spawn_blocking(move || {
        let process = (prompt.process_id, prompt.process_generation);
        let config = claude_process_config(process.0)?;
        let path = claude_transcript(&config, &prompt.identity.id)?;
        let (target, mut destination) = ClaudeTranscript::open(path)?;
        let anchor = if let Some(clear) = clear {
            clear.transcript.as_ref()?.open_matching()?;
            clear
        } else {
            continuation_anchor(&prompt, &history, &config, &target, &mut destination)?
        };
        let uid = worker_effective_uid()?;
        (process_stamp(process.0, uid)?.0 == process.1).then_some((anchor, target))
    })
    .await
    .map_err(|_| HostUnavailable)
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn continuation_anchor(
    prompt: &ForegroundClaudePrompt,
    history: &[crate::observation::ClaudeLaunch],
    config: &Path,
    target: &ClaudeTranscript,
    destination: &mut std::fs::File,
) -> Option<crate::observation::ClaudeLaunch> {
    use crate::observation::{ClaudeLaunch, matches_claude_session};

    let process = (prompt.process_id, prompt.process_generation);
    let uid = worker_effective_uid()?;
    let (start, _) = process_stamp(process.0, uid)?;
    if start != process.1 {
        return None;
    }
    let arguments = process_arguments(process.0)?;
    let mut launch_source = None;
    let mut fork = false;
    let mut arguments = arguments.iter().skip(1);
    while let Some(arg) = arguments.next() {
        if arg == "--fork-session" {
            fork = true;
        } else if arg == "--resume" || arg == "-r" {
            if launch_source.is_some() {
                return None;
            }
            launch_source = Some(arguments.next()?.to_str()?);
        } else if let Some(source) = arg.to_str()?.strip_prefix("--resume=")
            && launch_source.replace(source).is_some()
        {
            return None;
        }
    }
    let source = launch_source.filter(|source| {
        fork || *source == prompt.identity.id
            || Path::new(source).file_stem().and_then(|stem| stem.to_str())
                == Some(prompt.identity.id.as_str())
    });
    if fork && source.is_none() {
        return None;
    }
    let source = source.unwrap_or(prompt.identity.id.as_str());
    let source_path = Path::new(source);
    let source_id = if source_path.extension().is_some_and(|ext| ext == "jsonl") {
        source_path.file_stem()?.to_str()?
    } else {
        source
    };
    let mut sources = history.iter().rev().filter(|known| {
        known.process != process && matches_claude_session(&known.binding, source_id)
    });
    if let Some(anchor) = sources.next() {
        if sources.any(|other| other.target != anchor.target) {
            return None;
        }
        let captured = anchor.transcript.as_ref()?;
        if source_path.extension().is_some_and(|ext| ext == "jsonl")
            && source_path.canonicalize().ok()? != captured.path
        {
            return None;
        }
        if fork {
            if source_id == prompt.identity.id
                || claude_transcript(config, source_id)? != captured.path
            {
                return None;
            }
            let source = captured.open_matching()?;
            if !shares_transcript_ancestry(source, destination) {
                return None;
            }
        } else if source_id != prompt.identity.id || captured != target {
            return None;
        }
        if !fork
            && history.iter().any(|known| {
                known.process != process
                    && matches_claude_session(&known.binding, source_id)
                    && process_stamp(known.process.0, uid)
                        .is_some_and(|(generation, _)| generation == known.process.1)
            })
        {
            return None;
        }
        return (process_stamp(process.0, uid)?.0 == process.1).then(|| anchor.clone());
    }
    // This launch names a conversation, but it has no corroborated seat
    // candidate in this Worker. Its own verified binding can still be used.
    if fork && source_id != prompt.identity.id {
        return None;
    }
    Some(ClaudeLaunch {
        target: prompt.identity.target.clone(),
        binding: prompt.identity.binding.clone(),
        process,
        transcript: Some(target.clone()),
    })
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ClaudeTranscript {
    path: PathBuf,
    id: azami_plugin::worker::ClaudeTranscriptId,
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
impl ClaudeTranscript {
    fn open(path: PathBuf) -> Option<(Self, std::fs::File)> {
        use rustix::fs::{Mode, OFlags, open};
        use std::os::unix::fs::MetadataExt as _;

        let file = std::fs::File::from(
            open(
                &path,
                OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK,
                Mode::empty(),
            )
            .ok()?,
        );
        let metadata = file.metadata().ok()?;
        if !metadata.is_file() {
            return None;
        }
        let created = metadata
            .created()
            .ok()?
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?;
        let id = [
            metadata.dev(),
            metadata.ino(),
            created.as_secs(),
            u64::from(created.subsec_nanos()),
        ];
        Some((Self { path, id }, file))
    }

    fn open_matching(&self) -> Option<std::fs::File> {
        let (opened, file) = Self::open(self.path.clone())?;
        (opened.id == self.id).then_some(file)
    }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
pub(crate) fn observed_claude_transcript(
    (pid, generation): (u32, std::num::NonZeroU64),
    session: &str,
) -> Option<ClaudeTranscript> {
    let uid = worker_effective_uid()?;
    if process_stamp(pid, uid)?.0 != generation {
        return None;
    }
    let config = claude_process_config(pid)?;
    let (transcript, _) = ClaudeTranscript::open(claude_transcript(&config, session)?)?;
    (process_stamp(pid, uid)?.0 == generation).then_some(transcript)
}

/// Read a conversation from an already verified Codex listener.
pub type CodexThreadProbe = for<'a> fn(&'a NativeSocket) -> HostFuture<'a, Option<String>>;

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) async fn window_codex_socket(
    socket: &Path,
    identity: &NativeSessionIdentity,
    window_id: &str,
    require_guardian: bool,
) -> Result<Option<NativeSocket>, NativeRouteRejection> {
    use NativeRouteRejection as Rejection;
    let Some(directory) = codex_launch_directory(window_id) else {
        return Ok(None);
    };
    match tokio::fs::symlink_metadata(&directory).await {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Ok(metadata) if metadata.is_dir() => {}
        _ => return Err(Rejection::SocketPermissions),
    }
    let path = directory.join("app.sock");
    let processes = crate::observation::foreground_processes(socket, &identity.target).await?;
    let uid = worker_effective_uid().ok_or(Rejection::WorkerIdentityUnavailable)?;
    let expected_address = format!("unix://{}", path.display());
    let mut client = None;
    let mut listener = None;
    for process in processes.iter().filter(|process| process.name == "codex") {
        let (stamp, parent) =
            process_stamp(process.pid, uid).ok_or(Rejection::ProcessUnavailable)?;
        let args = process_arguments(process.pid).ok_or(Rejection::ProcessUnavailable)?;
        let candidate = (process.pid, stamp, parent);
        let matched = if dedicated_codex_socket(&args).as_deref() == Some(path.as_path()) {
            &mut client
        } else if args.get(1).is_some_and(|arg| arg == "app-server")
            && args.get(2).is_some_and(|arg| arg == "--listen")
            && args
                .get(3)
                .is_some_and(|arg| arg == expected_address.as_str())
        {
            &mut listener
        } else {
            continue;
        };
        if matched.replace(candidate).is_some() {
            return Err(Rejection::ForegroundMultiple);
        }
        if process_stamp(process.pid, uid) != Some((stamp, parent)) {
            return Err(Rejection::ProcessGenerationMismatch);
        }
    }
    let (Some((_, _, parent)), Some((process_id, process_generation, listener_parent))) =
        (client, listener)
    else {
        return Err(Rejection::ForegroundMismatch);
    };
    if parent != listener_parent || process_stamp(parent, uid).is_none() {
        return Err(Rejection::ForegroundMismatch);
    }
    if require_guardian {
        let guardian_args = process_arguments(parent).ok_or(Rejection::ProcessUnavailable)?;
        if guardian_args
            .get(1)
            .is_none_or(|argument| argument != "--azami-codex-guardian")
            || guardian_args.get(2).map(Path::new) != Some(directory.as_path())
        {
            return Err(Rejection::ForegroundMismatch);
        }
    }
    Ok(Some(NativeSocket {
        path,
        process_id,
        process_generation,
        #[cfg(target_os = "macos")]
        identity: identity.clone(),
    }))
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) fn codex_launch_directory(window_id: &str) -> Option<PathBuf> {
    let prefix = window_id.get(..32)?;
    (window_id.len() == 64 && window_id.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .then(|| Path::new("/tmp").join(format!("azami-codex-{prefix}")))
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
fn dedicated_codex_socket(arguments: &[std::ffi::OsString]) -> Option<PathBuf> {
    let args = arguments.get(1..)?;
    let args = args.split(|arg| arg == "--").next()?;
    let path = args
        .windows(2)
        .find_map(|pair| (pair[0] == "--remote").then(|| pair[1].to_str()).flatten())
        .or_else(|| {
            args.iter()
                .find_map(|arg| arg.to_str()?.strip_prefix("--remote="))
        })?;
    let path = Path::new(path.strip_prefix("unix://")?);
    (path.is_absolute()
        && path.file_name()? == "app.sock"
        && path
            .parent()?
            .file_name()?
            .to_str()?
            .starts_with("azami-codex-"))
    .then(|| path.to_owned())
}

#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
#[tokio::test]
async fn an_ordinary_codex_window_does_not_ask_for_foreground_processes() {
    use sha2::{Digest, Sha256};

    let fixture = tempfile::tempdir_in("/tmp").unwrap();
    let socket = fixture.path().join("herdr.sock");
    let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
    listener.set_nonblocking(true).unwrap();
    let host = HerdrWorkerHost {
        socket: Mutex::new(Arc::new(socket)),
        default_socket: None,
        launches: Arc::default(),
        codex_thread: None,
    };
    let target = azami_plugin::TargetId("pane".into());
    let identity = NativeSessionIdentity {
        target,
        binding: azami_plugin::SessionId("binding".into()),
        agent_label: "codex".into(),
        id: "session".into(),
    };
    let window = hex::encode(Sha256::digest(
        fixture.path().as_os_str().as_encoded_bytes(),
    ));
    assert!(!codex_launch_directory(&window).unwrap().exists());
    assert!(
        tokio::time::timeout(
            std::time::Duration::from_secs(1),
            host.native_socket_for_window(&identity, &window)
        )
        .await
        .unwrap()
        .unwrap()
        .is_none()
    );
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
#[test]
fn codex_dedicated_socket_requires_the_launcher_path() {
    let parse = |args: &[&str]| {
        dedicated_codex_socket(
            &args
                .iter()
                .map(std::ffi::OsString::from)
                .collect::<Vec<_>>(),
        )
    };
    assert_eq!(
        parse(&[
            "codex",
            "--remote",
            "unix:///tmp/azami-codex-one/app.sock",
            "resume",
            "thread"
        ]),
        Some(PathBuf::from("/tmp/azami-codex-one/app.sock"))
    );
    assert_eq!(
        parse(&["codex", "--remote=unix:///tmp/azami-codex-two/app.sock"]),
        Some(PathBuf::from("/tmp/azami-codex-two/app.sock"))
    );
    for args in [
        vec!["codex", "--no-daemon"],
        vec!["codex", "--remote", "unix:///tmp/shared.sock"],
        vec![
            "codex",
            "--",
            "--remote=unix:///tmp/azami-codex-one/app.sock",
        ],
    ] {
        assert!(parse(&args).is_none());
    }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn claude_transcript(config: &Path, session: &str) -> Option<PathBuf> {
    if session.len() != 36
        || !session
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() || byte == b'-')
    {
        return None;
    }
    let name = format!("{session}.jsonl");
    let mut transcript = None;
    for directory in std::fs::read_dir(config.join("projects")).ok()?.take(512) {
        let directory = directory.ok()?;
        if directory.file_type().ok()?.is_dir() {
            let candidate = directory.path().join(&name);
            if std::fs::symlink_metadata(&candidate).is_ok_and(|metadata| metadata.is_file())
                && transcript.replace(candidate.canonicalize().ok()?).is_some()
            {
                return None;
            }
        }
    }
    transcript
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn shares_transcript_ancestry(source: std::fs::File, destination: &mut std::fs::File) -> bool {
    use std::collections::HashSet;

    let mut ancestors = HashSet::new();
    if transcript_records(source, |record| {
        if let Some(id) = record.uuid {
            ancestors.insert(id);
        }
        false
    })
    .is_some()
        && !ancestors.is_empty()
    {
        return transcript_records(destination, |record| {
            record.parent_uuid.is_some_and(|id| ancestors.contains(&id))
                && record.uuid.is_some_and(|id| ancestors.contains(&id))
        })
        .unwrap_or(false);
    }
    false
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct TranscriptRecord {
    uuid: Option<String>,
    parent_uuid: Option<String>,
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn transcript_records(
    file: impl std::io::Read,
    mut found: impl FnMut(TranscriptRecord) -> bool,
) -> Option<bool> {
    use std::io::{BufRead as _, BufReader};

    for line in BufReader::new(file.take(2 * 1024 * 1024)).split(b'\n') {
        if let Ok(record) = serde_json::from_slice::<TranscriptRecord>(&line.ok()?)
            && found(record)
        {
            return Some(true);
        }
    }
    Some(false)
}

#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
fn verify_claude_registry(
    config: &Path,
    pid: u32,
    socket: &Path,
    expected_session: &str,
) -> Result<(), NativeRouteRejection> {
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
    version: Option<String>,
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
impl ClaudeObservation {
    pub(crate) fn generation(&self) -> (u32, std::num::NonZeroU64) {
        (self.foreground.pid, self.foreground.generation)
    }

    fn into_verified_prompt(
        self,
        ancestry: &[(u32, std::num::NonZeroU64)],
        session: &str,
    ) -> Option<ForegroundClaudePrompt> {
        (!self.continuity_only
            && self.identity.id == session
            && ancestry.contains(&self.generation())
            && self.version.as_deref() == Some("2.1.348"))
        .then_some(ForegroundClaudePrompt {
            anchor_target: self.identity.target.clone(),
            anchor_binding: self.identity.binding.clone(),
            anchor_process: self.generation(),
            anchor_transcript: None,
            transcript: None,
            identity: self.identity,
            process_id: self.foreground.pid,
            process_generation: self.foreground.generation,
        })
    }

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
) -> Result<ClaudeObservation, NativeRouteRejection> {
    resolve_claude_at(
        herdr,
        target,
        Path::new("/private/tmp/cc-socks"),
        claude_process_config,
    )
    .await
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
async fn resolve_claude_at(
    herdr: &Path,
    target: &azami_plugin::TargetId,
    root: &Path,
    process_config: impl FnOnce(u32) -> Option<PathBuf> + Send + 'static,
) -> Result<ClaudeObservation, NativeRouteRejection> {
    use NativeRouteRejection as Rejection;
    use tokio::net::UnixStream;

    #[cfg(target_os = "macos")]
    let uid = worker_effective_uid().ok_or(Rejection::WorkerIdentityUnavailable)?;
    #[cfg(target_os = "linux")]
    let uid = UnixStream::pair()
        .and_then(|(stream, _)| stream.peer_cred())
        .map_err(|_| Rejection::WorkerIdentityUnavailable)?
        .uid();

    let mut observed = claude_foreground(herdr, target, root, uid).await?;
    let pid = observed.pid;
    let (config, registration, modified) = tokio::task::spawn_blocking(move || {
        let config = process_config(pid).ok_or(Rejection::ObservationUnavailable)?;
        let (registration, modified) = read_claude_registration(&config, pid, uid)?;
        Ok::<_, Rejection>((config, registration, modified))
    })
    .await
    .map_err(|_| Rejection::ObservationUnavailable)??;
    let path = observed.path.clone().or_else(|| {
        registration
            .messaging_socket_path
            .clone()
            .filter(|path| std::fs::symlink_metadata(path).is_ok())
    });
    let mut socket_file = None;
    let peer = if let Some(path) = &path {
        socket_file = Some(verify_registered_socket(
            &registration,
            modified,
            path,
            uid,
        )?);
        match UnixStream::connect(path).await {
            Ok(stream) => {
                verify_claude_peer(&stream, pid, uid)?;
                Some(stream)
            }
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::ConnectionRefused | std::io::ErrorKind::NotFound
                ) =>
            {
                None
            }
            Err(_) => return Err(Rejection::SocketConnectFailed),
        }
    } else {
        None
    };
    if claude_foreground(herdr, target, root, uid).await? != observed {
        return Err(Rejection::ForegroundChanged);
    }
    observed.path.clone_from(&path);
    let confirmed = tokio::task::spawn_blocking(move || {
        let (confirmed, modified) = read_claude_registration(&config, pid, uid)?;
        if confirmed != registration {
            return Err(Rejection::ForegroundChanged);
        }
        if let Some(path) = path.as_deref()
            && Some(verify_registered_socket(&confirmed, modified, path, uid)?) != socket_file
        {
            return Err(Rejection::SocketChanged);
        }
        Ok(confirmed)
    })
    .await
    .map_err(|_| Rejection::ObservationUnavailable)??;
    if let Some(stream) = &peer {
        verify_claude_peer(stream, pid, uid)?;
    }
    Ok(ClaudeObservation {
        conversation: confirmed.conversation(observed.generation),
        identity: crate::observation::claude_identity(target, confirmed.session_id),
        foreground: observed,
        continuity_only: peer.is_none(),
        version: confirmed.version,
    })
}

#[cfg(target_os = "linux")]
async fn claude_foreground(
    herdr: &Path,
    target: &azami_plugin::TargetId,
    _root: &Path,
    uid: u32,
) -> Result<ClaudeForeground, NativeRouteRejection> {
    use NativeRouteRejection as Rejection;
    use std::os::unix::fs::MetadataExt as _;
    let mut candidates = crate::observation::foreground_processes(herdr, target)
        .await?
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
    Ok(ClaudeForeground {
        pid,
        generation,
        path: claude_socket(pid),
    })
}

#[cfg(target_os = "macos")]
async fn claude_foreground(
    herdr: &Path,
    target: &azami_plugin::TargetId,
    root: &Path,
    uid: u32,
) -> Result<ClaudeForeground, NativeRouteRejection> {
    use NativeRouteRejection as Rejection;

    let processes = crate::observation::foreground_processes(herdr, target).await?;
    if processes.is_empty() {
        return Err(Rejection::ForegroundEmpty);
    }
    let mut candidate = None;
    for agent in processes.into_iter().filter(|process| process.pid != 0) {
        let path = match private_macos_socket_path(root, agent.pid, uid) {
            Ok(path) => Some(path),
            Err(Rejection::SocketMissing)
                if agent.name == "claude"
                    || claude_process_config(agent.pid).is_some_and(|config| {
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
    Ok(ClaudeForeground {
        pid: agent.pid,
        generation,
        path,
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
) -> Result<std::num::NonZeroU64, NativeRouteRejection> {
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
    macos_process_generation(&info).ok_or(unavailable)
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

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    use azami_plugin::claude_process::{ReceiptHookCaller, receipt_hook_caller};
    use azami_plugin::{SessionId, TargetId};

    use super::*;

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn use_requires_the_qualified_live_foreground_runtime() {
        let observation = |version: Option<&str>, continuity_only| ClaudeObservation {
            identity: crate::observation::claude_identity(&TargetId("pane".into()), "new".into()),
            conversation: ProcessConversation {
                pid: 42,
                generation: NonZeroU64::new(5).unwrap(),
                session_id: "new".into(),
            },
            foreground: ClaudeForeground {
                pid: 42,
                generation: NonZeroU64::new(5).unwrap(),
                path: None,
            },
            continuity_only,
            version: version.map(str::to_owned),
        };
        let qualified = Some("2.1.348");
        let caller = [(42, NonZeroU64::new(5).unwrap())];
        let replaced = [(42, NonZeroU64::new(6).unwrap())];
        let verified = observation(qualified, false)
            .into_verified_prompt(&caller, "new")
            .unwrap();
        assert_eq!(verified.process_generation.get(), 5);
        for candidate in [
            observation(None, false).into_verified_prompt(&caller, "new"),
            observation(Some("2.1.351"), false).into_verified_prompt(&caller, "new"),
            observation(qualified, true).into_verified_prompt(&caller, "new"),
            observation(qualified, false).into_verified_prompt(&replaced, "new"),
            observation(qualified, false).into_verified_prompt(&caller, "old"),
        ] {
            assert_eq!(candidate, None);
        }
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn unrelated_in_process_resume_only_offers_its_own_binding() {
        let pid = std::process::id();
        let uid = worker_effective_uid().unwrap();
        let (generation, _) = process_stamp(pid, uid).unwrap();
        let target = TargetId("pane".into());
        let original = crate::observation::ClaudeLaunch {
            target: target.clone(),
            binding: crate::observation::claude_identity(&target, "old-conversation".into())
                .binding,
            process: (pid, generation),
            transcript: None,
        };
        let identity =
            crate::observation::claude_identity(&target, "unrelated-conversation".into());
        let prompt = ForegroundClaudePrompt {
            anchor_target: target,
            anchor_binding: identity.binding.clone(),
            anchor_process: (pid, generation),
            anchor_transcript: None,
            transcript: None,
            process_id: pid,
            process_generation: generation,
            identity,
        };
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("unrelated.jsonl");
        std::fs::write(&path, "{}\n").unwrap();
        let (target, mut file) = ClaudeTranscript::open(path).unwrap();
        let candidate = continuation_anchor(
            &prompt,
            std::slice::from_ref(&original),
            directory.path(),
            &target,
            &mut file,
        )
        .unwrap();
        assert_eq!(candidate.binding, prompt.identity.binding);
        assert_ne!(candidate.binding, original.binding);
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn fork_requires_shared_records_after_its_transcript_appears() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("source.jsonl");
        let fork = directory.path().join("fork.jsonl");
        let ancestry = concat!(
            "{\"uuid\":\"first\",\"parentUuid\":null}\n",
            "{\"uuid\":\"second\",\"parentUuid\":\"first\"}\n",
        );
        std::fs::write(&source, ancestry).unwrap();
        let (captured, _) = ClaudeTranscript::open(source.clone()).unwrap();
        assert!(ClaudeTranscript::open(fork.clone()).is_none());
        let check = || {
            let mut destination = ClaudeTranscript::open(fork.clone()).unwrap().1;
            shares_transcript_ancestry(captured.open_matching().unwrap(), &mut destination)
        };
        std::fs::write(&fork, "{\"uuid\":\"other\",\"parentUuid\":\"first\"}\n").unwrap();
        assert!(!check());
        std::fs::write(&fork, ancestry).unwrap();
        assert!(check());

        // A rename-replacement after the identity check cannot change the bytes
        // read from the validated descriptor. A later resume rejects the new file.
        let opened = captured.open_matching().unwrap();
        let replacement = directory.path().join("replacement.jsonl");
        std::fs::write(&replacement, "{}\n").unwrap();
        std::fs::rename(&replacement, &source).unwrap();
        let mut destination = ClaudeTranscript::open(fork).unwrap().1;
        assert!(shares_transcript_ancestry(opened, &mut destination));
        assert!(captured.open_matching().is_none());
    }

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
        let result = claude_process_config(child.id());
        let marker_matches = |session| {
            claude_process_environment(child.id(), |entries| {
                claude_hook_session_marker(entries, session)
            })
        };
        let matching = marker_matches("old-session");
        let different = marker_matches("new-session");
        drop(child.stdin.take());
        assert!(child.wait().unwrap().success());
        assert_eq!(matching, Some(true));
        assert_eq!(different, Some(false));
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
        let registry = directory.path().join("sessions");
        fs::create_dir(&registry).unwrap();
        fs::set_permissions(&registry, fs::Permissions::from_mode(0o700)).unwrap();
        // Keep synthetic helpers outside the kernel PID range.
        let extra_pid = 2_000_001;
        let mut sockets = [pid, extra_pid]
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
                            "pid": pid, "name": bsd_process_name(&agent_info.pbi_comm).unwrap()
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
                    if !close_socket {
                        let root = root.clone();
                        let config = directory.path().to_path_buf();
                        let window = crate::picker::native_window_fixture(
                            &herdr_path,
                            move |herdr, target, raw| {
                                assert!(raw.is_none());
                                let root = root.clone();
                                let config = config.clone();
                                async move {
                                    resolve_claude_at(&herdr, &target, &root, move |_| Some(config))
                                        .await.ok().filter(|observed| !observed.continuity_only)
                                        .map(|observed| observed.identity.binding)
                                }
                            },
                        ).await;
                        assert_eq!(window.name, "Claude");
                        assert!(matches!(window.agent, Some(crate::picker::PickerAgent::Claude)));
                        assert_eq!(window.session.as_ref(), Some(&selected.identity.binding));
                    }
                    if close_socket {
                        sockets.clear();
                        let config = directory.path().to_path_buf();
                        let observed = resolve_claude_at(&herdr_path, &target, &root, move |_| Some(config)).await?;
                        assert_eq!(observed.identity, selected.identity);
                        assert_eq!(observed.generation().1, selected.process_generation);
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
        let uid = worker_effective_uid().unwrap();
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
    #[test]
    fn unmarked_receipt_callers_use_the_nearest_agent_in_either_nesting_order() {
        use std::{
            io::{BufRead as _, BufReader},
            os::unix::fs::{DirBuilderExt as _, symlink},
            process::{Command, Stdio},
        };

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
            let mut process = Command::new(outer)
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
                .spawn()
                .unwrap();
            let mut output = BufReader::new(process.stdout.take().unwrap());
            let pid = std::io::Read::by_ref(&mut output)
                .lines()
                .map(|line| line.unwrap())
                .find_map(|line| {
                    line.trim()
                        .strip_prefix("receipt-fixture=")
                        .map(str::to_owned)
                })
                .expect("the inner fixture reported its PID")
                .parse()
                .unwrap();
            let matching = receipt_hook_caller(pid, "claude-session");
            let unrelated = receipt_hook_caller(pid, "unrelated");
            drop(process.stdin.take());
            assert!(process.wait().unwrap().success());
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
