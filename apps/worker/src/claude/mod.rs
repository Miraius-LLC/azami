//! Ordinary Claude terminals and their union with optional plugin observations.

pub mod codex_placement;
mod mixed;
mod native_codex;
mod plain;
mod qualified;
mod terminal;
mod window_pins;

use std::{
    num::NonZeroU64,
    path::{Path, PathBuf},
    sync::Arc,
    time::Instant,
};

use azami_plugin::{
    HostFuture, HostUnavailable, ObservationSubscription, SessionId, Submission, SubmissionOutcome,
    TargetId, WorkerHost,
    worker::{NativeRouteRejection, NativeSessionIdentity, NativeSocket, ReceiptSessionMatch},
};

use crate::continuation::{ClaudeHookCaller, ContinuationHost, ForegroundClaudePrompt};

pub(crate) use qualified::{
    ClaudeReconnect, ReconnectDestination, ReconnectRejection, ReconnectSource,
    observed_claude_transcript,
};

/// The terminal adapter's stored binding format for Claude conversations.
#[derive(Clone, Copy)]
pub struct ConversationBinding {
    pub encode: fn(&str) -> SessionId,
    pub decode: fn(&SessionId) -> Option<String>,
}

impl ConversationBinding {
    fn matches(self, binding: &SessionId, session: &str) -> bool {
        !session.is_empty() && *binding == (self.encode)(session)
    }
}

/// Qualify a registered conversation using foreground facts from the adapter.
pub fn qualify_adapter_foreground<'a>(
    foreground: &'a (
            dyn Fn() -> HostFuture<
        'a,
        Result<Vec<azami_plugin::claude_process::ForegroundProcess>, NativeRouteRejection>,
    > + Sync
        ),
) -> HostFuture<'a, Result<azami_plugin::claude_process::ObservedConversation, NativeRouteRejection>>
{
    use azami_plugin::claude_process::{claude_process_config, qualify_foreground};

    Box::pin(qualify_foreground(
        foreground,
        Path::new("/private/tmp/cc-socks"),
        claude_process_config,
    ))
}

/// A foreground process captured while its local SessionStart hook was connected.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct LocalClaudeStart {
    pub(crate) pid: u32,
    pub(crate) start: NonZeroU64,
    pub(crate) session: String,
}

/// Private directory used by ordinary-terminal Codex launches.
pub fn native_codex_directory(root: PathBuf) -> std::io::Result<PathBuf> {
    native_codex::prepare(root)
}

/// Return the local launch directory root, without creating it.
pub fn native_codex_root(receipt: &Path, credentials: &Path, origin: &str) -> PathBuf {
    native_codex::root(receipt, credentials, origin)
}

/// Check whether the guardian directory is inside a private registration root.
pub fn is_native_codex_launch(directory: &Path) -> bool {
    native_codex::is_launch(directory)
}

/// Publish the two children of this Codex launch after the listener is ready.
pub fn publish_native_codex(
    directory: &std::path::Path,
    server: u32,
    tui: u32,
    selection: Option<std::ffi::OsString>,
) -> std::io::Result<()> {
    native_codex::publish(directory, server, tui, selection)
}

/// Withdraw the local record owned by this launch.
pub fn withdraw_native_codex(directory: &std::path::Path) {
    native_codex::clean(directory);
}

/// Locate the controlling terminal for a CLI invoked by a native Codex launch.
pub fn native_codex_caller_target(root: &Path) -> Option<TargetId> {
    Some(
        native_codex::caller(Some(root), std::process::id())??
            .identity
            .target,
    )
}

/// Verify a CLI caller's native Codex conversation before using a Member seat.
pub async fn native_codex_caller_session(root: PathBuf, target: &TargetId) -> Option<SessionId> {
    let route =
        tokio::task::spawn_blocking(move || native_codex::caller(Some(&root), std::process::id()))
            .await
            .ok()???;
    if &route.identity.target != target {
        return None;
    }
    native_codex::current_conversation(&route.socket, target)
        .await
        .map(SessionId)
}

/// Name the terminal whose foreground holds this exact process launch.
pub(crate) fn foreground_terminal(
    (pid, start): (u32, std::num::NonZeroU64),
    uid: u32,
) -> Option<String> {
    let window = terminal::TerminalWindow::foreground(pid, uid)?;
    window.still_hosts(pid, uid, start).then(|| window.id())
}

/// Whether this command runs inside a managed Codex window.
pub fn inside_codex() -> bool {
    native_codex::contains_caller(std::process::id())
}

/// Whether a Claude Code variable in this command must come from inside its Codex window.
pub fn codex_opened_without_claude() -> bool {
    native_codex::opened_without_claude(std::process::id())
}

/// Whether another Codex, started inside a managed Codex window, runs this command.
///
/// Codex gives its commands the root session, which child agents share. Only a session
/// other than the seated conversation needs an answer from the window's App Server, which
/// has both open unless the seat belongs to a window around it.
pub async fn nested_codex_caller(seated: &str) -> bool {
    let session = azami_agent_runtime::bundled_definitions()
        .into_iter()
        .flatten()
        .find_map(|agent| agent.session_env)
        .and_then(|variable| std::env::var(variable).ok())
        .filter(|session| !session.is_empty() && session != seated);
    match session {
        Some(session) => {
            native_codex::is_foreign_session(std::process::id(), &session, seated).await
        }
        None => false,
    }
}

/// Verify a process is the foreground owner of an ordinary terminal.
pub fn native_foreground(pid: u32) -> Option<(TargetId, azami_plugin::worker::TerminalForeground)> {
    let window = terminal::TerminalWindow::foreground(
        pid,
        azami_plugin::unix_process::worker_effective_uid()?,
    )?;
    let window_pins::Leader(leader, birth) = window.leader();
    Some((
        TargetId(window.id()),
        azami_plugin::worker::TerminalForeground {
            instance: (leader, birth),
            pids: vec![pid],
        },
    ))
}

type ReadSelection = dyn Fn(
        Vec<String>,
        Box<dyn azami_plugin::worker::PaneQualifier>,
    ) -> HostFuture<'static, Result<Vec<azami_plugin::PaneObservation>, HostUnavailable>>
    + Send
    + Sync;

struct LocalConversation {
    window_id: Option<String>,
    identity: Option<NativeSessionIdentity>,
}

/// A local native observer with an optional terminal adapter.
pub struct ClaudeHost {
    plain: plain::PlainClaude,
    terminal: Option<Arc<dyn WorkerHost>>,
    windows: mixed::Windows,
    qualified: Option<Arc<qualified::QualifiedHost>>,
    read_selection: Option<Box<ReadSelection>>,
}

impl ClaudeHost {
    #[cfg(test)]
    pub(crate) fn with_test_config(mut self, config: PathBuf) -> Self {
        self.plain = plain::PlainClaude::from_test_config(config);
        self
    }

    /// Attach plugin observations to an independently observed native terminal set.
    pub fn new(terminal: Option<Arc<dyn WorkerHost>>) -> Self {
        Self {
            plain: plain::PlainClaude::new(),
            terminal,
            windows: mixed::Windows::default(),
            qualified: None,
            read_selection: None,
        }
    }

    /// Use the Worker qualification for local pane evidence when a terminal is present.
    pub fn with_terminal<T>(terminal: Arc<T>, binding: ConversationBinding) -> Self
    where
        T: WorkerHost + azami_plugin::worker::TerminalHost + 'static,
    {
        let qualified = Arc::new(qualified::QualifiedHost::new(terminal, binding));
        Self {
            qualified: Some(Arc::clone(&qualified)),
            ..Self::new(Some(qualified))
        }
    }

    /// Bind the executable's terminal adapter to the local target resolution socket.
    pub fn with_selection_reader(
        mut self,
        read: impl Fn(
            Vec<String>,
            Box<dyn azami_plugin::worker::PaneQualifier>,
        ) -> HostFuture<
            'static,
            Result<Vec<azami_plugin::PaneObservation>, HostUnavailable>,
        > + Send
        + Sync
        + 'static,
    ) -> Self {
        self.read_selection = Some(Box::new(read));
        self
    }

    pub(crate) fn claude_reconnect(
        &self,
        peer_pid: u32,
        lookup: bool,
    ) -> HostFuture<'_, Result<ClaudeReconnect, ReconnectRejection>> {
        match &self.qualified {
            Some(host) => host.claude_reconnect(peer_pid, lookup),
            None => Box::pin(std::future::ready(Err(ReconnectRejection::Unsupported))),
        }
    }

    pub(crate) fn confirm_claude_reconnect<'a>(
        &'a self,
        destination: &'a ReconnectDestination,
    ) -> HostFuture<'a, bool> {
        match &self.qualified {
            Some(host) => host.confirm_claude_reconnect(destination),
            None => Box::pin(std::future::ready(false)),
        }
    }

    /// Restore the address published by the previous delivery Worker.
    #[must_use]
    pub fn with_window_pins(mut self, directory: PathBuf, publishes_observations: bool) -> Self {
        self.windows = mixed::Windows::persistent(directory, publishes_observations);
        self
    }

    /// Use only the launch records for this Worker's local configuration.
    pub fn with_native_codex_root(mut self, root: Option<PathBuf>) -> Self {
        self.plain.codex_root = root;
        self
    }

    /// Read the correspondence published by this Worker's terminal observations.
    pub async fn resolve_adapter_targets(
        &self,
        request: &crate::target_resolution::Request,
    ) -> Result<Vec<crate::target_resolution::Target>, HostUnavailable> {
        let mut targets = self.windows.resolve(request);
        if request.sources.is_empty() {
            // A Picker snapshot is paired with its own verified adapter view.
            return Ok(targets);
        }
        targets.retain(|target| target.source_session.is_some());
        let (Some(read), Some(qualified)) = (&self.read_selection, &self.qualified) else {
            return Ok(Vec::new());
        };
        if targets.is_empty() {
            return Ok(Vec::new());
        }
        let panes = read(
            targets.iter().map(|target| target.source.clone()).collect(),
            qualified.selection_qualifier(),
        )
        .await?;
        Ok(targets
            .into_iter()
            .filter(|target| {
                panes.iter().any(|pane| {
                    pane.target.0 == target.source
                        && pane.window_id == target.source_window
                        && pane.session.as_ref().is_some_and(|session| {
                            target.source_session.as_ref() == Some(&session.id.0)
                        })
                })
            })
            .collect())
    }

    /// Resolve a CLI caller using its own verified process ancestry.
    pub fn local_caller_target(session: &str) -> Option<TargetId> {
        plain::calling_target(session)
    }

    /// Verify the ordinary terminal's current session before starting a Member exchange.
    pub async fn local_member_session(
        target: &TargetId,
        caller: &str,
    ) -> Result<Option<SessionId>, HostUnavailable> {
        Ok(plain::calling_identity(caller.to_owned())
            .await?
            .filter(|identity| &identity.target == target)
            .map(|identity| identity.binding))
    }

    /// Learn the configuration of a still-matching local startup observation.
    pub async fn refresh_local_terminal(&self, observation: LocalClaudeStart) {
        self.plain.refresh(observation).await;
    }

    fn native_target(&self, target: &TargetId) -> Option<TargetId> {
        if target.0.starts_with("tty:") {
            return Some(target.clone());
        }
        self.windows.alias(target).map(|(target, _)| target)
    }

    fn plugin_target(&self, target: &TargetId) -> Option<&dyn WorkerHost> {
        if self.native_target(target).is_some() || self.windows.hidden(target) {
            return None;
        }
        self.terminal.as_deref()
    }

    async fn local_socket(
        &self,
        target: &TargetId,
        native: &TargetId,
    ) -> Result<(NativeSocket, NativeSessionIdentity), NativeRouteRejection> {
        let (socket, identity) = self.plain.socket(native).await?;
        if target == native {
            return Ok((socket, identity));
        }
        let (current, proof) = self
            .windows
            .alias(target)
            .ok_or(NativeRouteRejection::ForegroundChanged)?;
        if &current != native
            || proof.verified_conversation.as_deref() != Some(identity.id.as_str())
            || proof.process != (socket.process_id, socket.process_generation)
        {
            return Err(NativeRouteRejection::ForegroundChanged);
        }
        let identity = NativeSessionIdentity {
            target: target.clone(),
            binding: SessionId(proof.binding),
            ..identity
        };
        #[cfg(target_os = "macos")]
        let socket = NativeSocket {
            identity: identity.clone(),
            ..socket
        };
        Ok((socket, identity))
    }

    async fn local_conversation(
        &self,
        target: &TargetId,
        native: &TargetId,
    ) -> Option<LocalConversation> {
        if let Ok((_, identity)) = self.local_socket(target, native).await {
            let window_id = if target == native {
                Some(target.0.clone())
            } else {
                self.windows.alias(target).map(|(_, proof)| proof.window)
            };
            return Some(LocalConversation {
                window_id,
                identity: Some(identity),
            });
        }
        if native != target {
            return None;
        }
        let receiver = crate::antigravity::for_window(native).await?;
        receiver.attached().then(|| LocalConversation {
            window_id: Some(receiver.target.0.clone()),
            identity: receiver.into_delivery_identity(),
        })
    }

    fn plugin_session(&self, session: &str) -> bool {
        let identities = self.plain.identities();
        !self
            .windows
            .project_native(identities)
            .iter()
            .any(|identity| identity.id == session)
    }
}

impl ContinuationHost for ClaudeHost {
    fn observe_session_start<'a>(
        &'a self,
        target: &'a str,
        session: &'a str,
    ) -> HostFuture<'a, ()> {
        Box::pin(self.refresh_session_start(target, session))
    }

    fn capture_claude_hook_caller<'a>(
        &'a self,
        session: &'a str,
        peer_pid: u32,
    ) -> HostFuture<'a, Result<Option<ClaudeHookCaller>, HostUnavailable>> {
        Box::pin(async move {
            match &self.qualified {
                Some(terminal) if self.plugin_session(session) => {
                    terminal.capture_claude_hook_caller(session, peer_pid).await
                }
                _ => Ok(None),
            }
        })
    }

    fn record_claude_clear_end(&self, session: &str, caller: &ClaudeHookCaller) {
        if let Some(terminal) = &self.qualified {
            terminal.record_claude_clear_end(session, caller);
        }
    }

    fn record_claude_clear<'a>(
        &'a self,
        session: &'a str,
        caller: &'a ClaudeHookCaller,
    ) -> HostFuture<'a, Result<(), HostUnavailable>> {
        Box::pin(async move {
            match &self.qualified {
                Some(terminal) if self.plugin_session(session) => {
                    terminal.record_claude_clear(session, caller).await
                }
                _ => Ok(()),
            }
        })
    }

    fn verify_foreground_claude_prompt<'a>(
        &'a self,
        session: &'a str,
        caller: &'a ClaudeHookCaller,
    ) -> HostFuture<'a, Result<Option<ForegroundClaudePrompt>, HostUnavailable>> {
        Box::pin(async move {
            match &self.qualified {
                Some(terminal) if self.plugin_session(session) => {
                    terminal
                        .verify_foreground_claude_prompt(session, caller)
                        .await
                }
                _ => Ok(None),
            }
        })
    }
}

impl ClaudeHost {
    pub(crate) fn confirm_foreground_claude_prompt<'a>(
        &'a self,
        prompt: &'a ForegroundClaudePrompt,
    ) -> HostFuture<'a, Result<bool, HostUnavailable>> {
        Box::pin(async move {
            match &self.qualified {
                Some(terminal) if self.plugin_target(&prompt.identity.target).is_some() => {
                    terminal.confirm_foreground_claude_prompt(prompt).await
                }
                _ => Ok(false),
            }
        })
    }

    /// Ask the observer to refresh after the pane provider sees the reported session.
    pub async fn refresh_session_start(&self, target: &str, session: &str) {
        let target = TargetId(target.to_owned());
        if let Some(qualified) = &self.qualified {
            qualified.refresh_session_start(&target, session).await;
        }
    }
}

impl WorkerHost for ClaudeHost {
    fn seed_ended_terminals(&self, recorded: Vec<azami_plugin::worker::EndedWindow>) {
        use azami_plugin::{claude_process::worker_effective_uid, unix_process::LaunchState};

        let Some(uid) = worker_effective_uid() else {
            return;
        };
        let terminals = recorded.into_iter().filter_map(|window| {
            let (leader, state) = terminal::recorded_leader(&window.window_id, uid)?;
            let process = match state {
                LaunchState::Ended => None,
                // Claude names its own process. Others leave only the shell that hosts them.
                LaunchState::Alive => Some(
                    azami_formation::PlainClaudeSession::parse(&window.session_id)
                        .map_or(leader, |session| (session.pid.get(), session.start)),
                ),
                LaunchState::Unknown => return None,
            };
            Some((window, process))
        });
        self.plain.seed_terminals(terminals);
    }

    fn recorded_terminals(
        &self,
    ) -> HostFuture<'_, Vec<(String, azami_plugin::worker::WindowOccupant)>> {
        Box::pin(self.windows.recorded_terminals())
    }

    fn supports_owned_observations(&self) -> bool {
        self.terminal
            .as_ref()
            .is_some_and(|terminal| terminal.supports_owned_observations())
    }

    fn observe(&self) -> HostFuture<'_, Result<ObservationSubscription, HostUnavailable>> {
        match &self.terminal {
            Some(terminal) => Box::pin(self.windows.observe(&self.plain, terminal.clone())),
            None => self.plain.observe(false),
        }
    }

    fn window_id_at<'a>(
        &'a self,
        target: &'a TargetId,
    ) -> HostFuture<'a, Result<Option<String>, HostUnavailable>> {
        Box::pin(async move {
            if let Some(native) = self.native_target(target) {
                return Ok(self
                    .local_conversation(target, &native)
                    .await
                    .and_then(|observation| observation.window_id));
            }
            match self.plugin_target(target) {
                Some(terminal) => terminal.window_id_at(target).await,
                None => Ok(None),
            }
        })
    }

    fn member_binding_at<'a>(
        &'a self,
        target: &'a TargetId,
        expected: Option<&'a SessionId>,
    ) -> HostFuture<'a, Result<Option<SessionId>, HostUnavailable>> {
        Box::pin(async move {
            if let Some(native) = self.native_target(target) {
                return Ok(self
                    .local_conversation(target, &native)
                    .await
                    .and_then(|observation| observation.identity)
                    .map(|identity| identity.binding)
                    .filter(|binding| expected.is_none_or(|expected| expected == binding)));
            }
            match self.plugin_target(target) {
                Some(terminal) => terminal.member_binding_at(target, expected).await,
                None => Ok(None),
            }
        })
    }

    fn native_sessions(
        &self,
    ) -> HostFuture<'_, Result<Vec<NativeSessionIdentity>, HostUnavailable>> {
        Box::pin(async move {
            let mut identities = self.windows.project_native(self.plain.identities());
            if let Some(terminal) = &self.terminal
                && let Ok(plugin) = terminal.native_sessions().await
            {
                identities.extend(
                    plugin
                        .into_iter()
                        .filter(|identity| self.plugin_target(&identity.target).is_some()),
                );
            }
            Ok(identities)
        })
    }

    fn native_sessions_at<'a>(
        &'a self,
        target: &'a TargetId,
    ) -> HostFuture<'a, Result<Vec<NativeSessionIdentity>, HostUnavailable>> {
        Box::pin(async move {
            if let Some(native) = self.native_target(target) {
                return Ok(self
                    .local_conversation(target, &native)
                    .await
                    .and_then(|observation| observation.identity)
                    .into_iter()
                    .collect());
            }
            match self.plugin_target(target) {
                Some(terminal) => terminal.native_sessions_at(target).await,
                None => Ok(Vec::new()),
            }
        })
    }

    fn native_session_is_foreground<'a>(
        &'a self,
        identity: &'a NativeSessionIdentity,
    ) -> HostFuture<'a, Result<bool, HostUnavailable>> {
        match self.plugin_target(&identity.target) {
            Some(terminal) => terminal.native_session_is_foreground(identity),
            None => Box::pin(std::future::ready(Err(HostUnavailable))),
        }
    }

    fn native_codex_hook_matches<'a>(
        &'a self,
        peer: u32,
        session: &'a str,
    ) -> HostFuture<'a, Option<bool>> {
        let root = self.plain.codex_root.clone();
        Box::pin(async move {
            let candidate =
                tokio::task::spawn_blocking(move || native_codex::caller(root.as_deref(), peer))
                    .await
                    .ok()??;
            let Some(route) = candidate else {
                return Some(false);
            };
            Some(crate::native_input::codex_only_loaded(&route.socket, session, false).await)
        })
    }

    fn native_socket_for_window<'a>(
        &'a self,
        identity: &'a NativeSessionIdentity,
        window_id: &'a str,
    ) -> HostFuture<'a, Result<Option<NativeSocket>, NativeRouteRejection>> {
        Box::pin(async move {
            if let Some(native) = self.native_target(&identity.target) {
                let (socket, current) = self.local_socket(&identity.target, &native).await?;
                if current != *identity || current.agent_label != "codex" || window_id != native.0 {
                    return Err(NativeRouteRejection::ForegroundMismatch);
                }
                if !crate::native_input::codex_only_loaded(&socket, &current.id, true).await {
                    return Err(NativeRouteRejection::CodexThreadMissing);
                }
                return Ok(Some(socket));
            }
            match self.plugin_target(&identity.target) {
                Some(terminal) => terminal.native_socket_for_window(identity, window_id).await,
                None => Ok(None),
            }
        })
    }

    fn native_socket_with_identity<'a>(
        &'a self,
        target: &'a TargetId,
    ) -> HostFuture<'a, Result<(NativeSocket, NativeSessionIdentity), NativeRouteRejection>> {
        Box::pin(async move {
            if let Some(native) = self.native_target(target) {
                return self.local_socket(target, &native).await;
            }
            self.plugin_target(target)
                .ok_or(NativeRouteRejection::PaneMismatch)?
                .native_socket_with_identity(target)
                .await
        })
    }

    fn native_socket_diagnostic<'a>(
        &'a self,
        target: &'a TargetId,
    ) -> HostFuture<'a, Result<NativeSocket, NativeRouteRejection>> {
        Box::pin(async move {
            self.native_socket_with_identity(target)
                .await
                .map(|(socket, _)| socket)
        })
    }

    fn native_socket<'a>(
        &'a self,
        target: &'a TargetId,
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

    fn is_foreground_process<'a>(
        &'a self,
        target: &'a TargetId,
        pid: u32,
    ) -> HostFuture<'a, Result<bool, HostUnavailable>> {
        Box::pin(async move {
            if let Some(native) = self.native_target(target) {
                return Ok(self
                    .local_socket(target, &native)
                    .await
                    .is_ok_and(|(socket, _)| socket.process_id == pid));
            }
            match self.plugin_target(target) {
                Some(terminal) => terminal.is_foreground_process(target, pid).await,
                None => Ok(false),
            }
        })
    }

    fn receipt_session_match<'a>(
        &'a self,
        session_id: &'a str,
        agent: Option<&'a str>,
    ) -> HostFuture<'a, Result<ReceiptSessionMatch, HostUnavailable>> {
        Box::pin(async move {
            match &self.terminal {
                Some(terminal) => terminal.receipt_session_match(session_id, agent).await,
                None => Ok(ReceiptSessionMatch::Missing),
            }
        })
    }

    fn submit<'a>(&'a self, submission: Submission<'a>) -> HostFuture<'a, SubmissionOutcome> {
        match self.plugin_target(submission.target) {
            Some(terminal) => terminal.submit(submission),
            None => Box::pin(std::future::ready(SubmissionOutcome::Unavailable)),
        }
    }

    fn submit_to_window<'a>(
        &'a self,
        submission: Submission<'a>,
        expected_window_id: &'a str,
    ) -> HostFuture<'a, SubmissionOutcome> {
        match self.plugin_target(submission.target) {
            Some(terminal) => terminal.submit_to_window(submission, expected_window_id),
            None => Box::pin(std::future::ready(SubmissionOutcome::Unavailable)),
        }
    }

    fn supports_first_input(&self) -> bool {
        self.terminal
            .as_deref()
            .is_some_and(WorkerHost::supports_first_input)
    }

    fn submit_first_input<'a>(
        &'a self,
        target: &'a TargetId,
        window_id: &'a str,
        body: &'a str,
        deadline: Instant,
    ) -> HostFuture<'a, SubmissionOutcome> {
        match self.plugin_target(target) {
            Some(terminal) => terminal.submit_first_input(target, window_id, body, deadline),
            None => Box::pin(std::future::ready(SubmissionOutcome::Unavailable)),
        }
    }
}
