//! Worker-side provider contracts.

use std::{
    fmt,
    future::Future,
    num::NonZeroU64,
    path::{Path, PathBuf},
    pin::Pin,
    time::{Instant, SystemTime},
};

/// How the locally observed session relates to a prompt hook.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReceiptSessionMatch {
    /// Exactly one current session matches the hook.
    Match,
    /// No current session has the hook's ID.
    Missing,
    /// Current evidence conflicts with the hook or is ambiguous.
    Mismatch,
    /// No observation provider is listening on the selected endpoint.
    ObserverAbsent,
}

impl ReceiptSessionMatch {
    /// Classify the number of snapshot entries with the reported session ID.
    pub const fn from_count(count: usize) -> Self {
        match count {
            0 => Self::Missing,
            1 => Self::Match,
            _ => Self::Mismatch,
        }
    }
}

/// A provider operation that can run on the Worker's async executor.
pub type HostFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Resolved non-secret settings passed to an enabled Worker provider.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProviderSettings {
    delivery_deadline_ms: NonZeroU64,
    socket_path: Option<PathBuf>,
}

impl ProviderSettings {
    /// Build the provider view from a resolved delivery deadline.
    pub fn new(delivery_deadline_ms: NonZeroU64) -> Self {
        Self {
            delivery_deadline_ms,
            socket_path: None,
        }
    }

    /// Attach the Worker-selected local socket to the provider settings.
    #[must_use]
    pub fn with_socket_path(mut self, socket_path: PathBuf) -> Self {
        self.socket_path = Some(socket_path);
        self
    }

    /// The resolved delivery deadline in milliseconds.
    pub fn delivery_deadline_ms(&self) -> NonZeroU64 {
        self.delivery_deadline_ms
    }

    /// The local socket selected by the Worker, if available.
    pub fn socket_path(&self) -> Option<&Path> {
        self.socket_path.as_deref()
    }
}

/// The activation contract for a provider offering Worker host services.
pub trait WorkerProvider: Send + Sync {
    /// Activate the provider with settings supplied by the Worker.
    fn activate(&self, settings: ProviderSettings) -> Result<Box<dyn WorkerHost>, HostUnavailable>;
}

/// The terminal's foreground list and the authenticated peer, if available.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub type StampedForeground = (Vec<TerminalProcess>, Option<TerminalPeer>);

/// Raw terminal queries used by the native Unix Worker.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub trait TerminalHost: Send + Sync {
    /// Whether the current subscription includes verified local ownership updates.
    fn supports_owned_observations(&self) -> bool;

    /// Check whether the terminal reports the process in a pane's foreground.
    fn is_foreground_process<'a>(
        &'a self,
        target: &'a TargetId,
        pid: u32,
    ) -> HostFuture<'a, Result<bool, HostUnavailable>>;

    /// Perform a guarded terminal submission.
    fn submit<'a>(&'a self, submission: Submission<'a>) -> HostFuture<'a, SubmissionOutcome>;

    /// Start the existing pane subscription with an optional native qualifier.
    fn observe_qualified(
        &self,
        qualifier: Option<Box<dyn PaneQualifier>>,
    ) -> HostFuture<'_, Result<ObservationSubscription, HostUnavailable>>;

    /// Read a selected pane from a stable terminal snapshot.
    fn pane_at<'a>(
        &'a self,
        target: &'a TargetId,
    ) -> HostFuture<'a, Result<Option<PaneObservation>, HostUnavailable>>;

    /// Read raw pane and session facts without native qualification.
    fn inventory<'a>(
        &'a self,
        target: Option<&'a TargetId>,
    ) -> HostFuture<'a, Result<TerminalInventory, HostUnavailable>>;

    /// Read foreground processes and the terminal peer authenticated for the given UID.
    fn stamped_foreground<'a>(
        &'a self,
        target: &'a TargetId,
        uid: u32,
    ) -> HostFuture<'a, Result<StampedForeground, NativeRouteRejection>>;
}

/// Native evidence supplied by the Worker alongside a pane refresh.
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PaneQualification {
    /// The PID and birth stamp of the verified foreground process.
    pub process: (u32, NonZeroU64),
    /// Whether the pane can establish continuity only.
    pub continuity_only: bool,
}

/// Native qualification of a stable terminal snapshot within its existing budget.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub trait PaneQualifier: Send + Sync {
    /// Reconcile the current pane map with the previous reported view.
    fn reconcile<'a>(
        &'a mut self,
        panes: &'a mut std::collections::BTreeMap<String, PaneObservation>,
        previous: &'a std::collections::BTreeMap<String, PaneObservation>,
        deadline: Instant,
    ) -> HostFuture<'a, std::collections::BTreeMap<String, PaneQualification>>;

    /// Wait for a local event that requires a fresh snapshot.
    fn changed(&self) -> HostFuture<'_, ()>;
}

/// A raw terminal inventory.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub struct TerminalInventory {
    /// Each pane, including the agent label even when a session ID was unavailable.
    pub candidates: Vec<TerminalPane>,
    /// The sessions for which the terminal reported a usable ID.
    pub sessions: Vec<NativeSessionIdentity>,
}

/// One terminal pane and its reported runtime, if known.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub struct TerminalPane {
    /// Target selected by this terminal.
    pub target: TargetId,
    /// The raw runtime label.
    pub agent_label: Option<String>,
}

/// One authenticated Unix terminal generation.
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TerminalPeer {
    /// The local socket peer UID.
    pub uid: u32,
    /// The local socket peer PID.
    pub pid: u32,
    /// The local socket peer process birth stamp.
    pub start: NonZeroU64,
}

/// A process reported as foreground by a terminal.
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[derive(Debug, Eq, PartialEq)]
pub struct TerminalProcess {
    /// The process ID.
    pub pid: u32,
    /// The terminal's process name.
    pub name: String,
}

/// The endpoint selected by an adapter and the setting that supplied it.
pub struct WorkerEndpoint {
    /// The local endpoint path.
    pub path: PathBuf,
    /// Name of the winning setting, or `default`.
    pub source: &'static str,
}

/// An adapter could not resolve its configured endpoint.
#[derive(Debug, thiserror::Error)]
#[error("{diagnostic}")]
pub struct WorkerEndpointError {
    /// A non-secret diagnostic about the adapter setting to correct.
    pub diagnostic: String,
}

/// An adapter's local endpoint selection and service installation probe.
pub trait WorkerServiceAdapter: Send + Sync {
    /// Stable identifier used for plugin-scoped settings.
    fn id(&self) -> &'static str;

    /// Locate the configured endpoint or detect that the adapter is absent.
    fn endpoint(
        &self,
        home: Option<&Path>,
        config: Option<&Path>,
        read_overrides: bool,
    ) -> Result<Option<WorkerEndpoint>, WorkerEndpointError>;

    /// Read the adapter-specific target of the current invocation.
    fn invoking_target(&self) -> Option<String>;

    /// Check that the endpoint answers and, when requested, owns the current target.
    fn probe<'a>(
        &self,
        endpoint: &'a Path,
        expected_target: Option<&'a str>,
    ) -> HostFuture<'a, Result<bool, HostUnavailable>>;
}

/// An active provider's observation and guarded submission services.
pub trait WorkerHost: Send + Sync {
    /// Start a new subscription with its initial snapshot.
    fn observe(&self) -> HostFuture<'_, Result<ObservationSubscription, HostUnavailable>>;

    /// Read the current identity of the window, independent of its conversation.
    fn window_id_at<'a>(
        &'a self,
        _target: &'a TargetId,
    ) -> HostFuture<'a, Result<Option<String>, HostUnavailable>> {
        Box::pin(std::future::ready(Ok(None)))
    }

    /// Whether this host verifies the local owner, pane, logon and tool channel.
    fn supports_owned_observations(&self) -> bool {
        false
    }

    /// Observe one target for ordinary Member authorization.
    fn member_binding_at<'a>(
        &'a self,
        target: &'a TargetId,
        _expected: Option<&'a SessionId>,
    ) -> HostFuture<'a, Result<Option<SessionId>, HostUnavailable>> {
        Box::pin(async move {
            let observation = self.observe().await?;
            let mut matches = observation
                .initial
                .panes
                .into_iter()
                .filter(|pane| &pane.target == target);
            let id = matches
                .next()
                .and_then(|pane| pane.session)
                .map(|session| session.id);
            Ok(id.filter(|id| !id.0.is_empty() && matches.next().is_none()))
        })
    }

    /// Read current native identities without interpreting opaque bindings.
    fn native_sessions(
        &self,
    ) -> HostFuture<'_, Result<Vec<NativeSessionIdentity>, HostUnavailable>> {
        Box::pin(std::future::ready(Ok(Vec::new())))
    }

    /// Read native identities for one offered target.
    fn native_sessions_at<'a>(
        &'a self,
        _target: &'a TargetId,
    ) -> HostFuture<'a, Result<Vec<NativeSessionIdentity>, HostUnavailable>> {
        self.native_sessions()
    }

    /// Capture the session marker and process ancestry while the hook is connected.
    fn capture_claude_hook_caller<'a>(
        &'a self,
        _session: &'a str,
        _peer_pid: u32,
    ) -> HostFuture<'a, Result<Option<ClaudeHookCaller>, HostUnavailable>> {
        Box::pin(std::future::ready(Ok(None)))
    }

    /// Record which observed session the caller is leaving through Claude's clear hook.
    fn record_claude_clear_end(&self, _session: &str, _caller: &ClaudeHookCaller) {}

    /// Record a positive SessionStart transition without treating it as prompt use.
    fn record_claude_clear<'a>(
        &'a self,
        _session: &'a str,
        _caller: &'a ClaudeHookCaller,
    ) -> HostFuture<'a, Result<(), HostUnavailable>> {
        Box::pin(std::future::ready(Ok(())))
    }

    /// Verify the captured hook with the foreground runtime and its lineage.
    /// The caller bounds this observation window.
    fn verify_foreground_claude_prompt<'a>(
        &'a self,
        _session: &'a str,
        _caller: &'a ClaudeHookCaller,
    ) -> HostFuture<'a, Result<Option<ForegroundClaudePrompt>, HostUnavailable>> {
        Box::pin(std::future::ready(Ok(None)))
    }

    /// Recheck the exact foreground launch before sending a seat claim.
    fn confirm_foreground_claude_prompt<'a>(
        &'a self,
        _prompt: &'a ForegroundClaudePrompt,
    ) -> HostFuture<'a, Result<bool, HostUnavailable>> {
        Box::pin(std::future::ready(Ok(false)))
    }

    /// Verify that a known native agent process is still foreground in the target.
    fn is_foreground_process<'a>(
        &'a self,
        _target: &'a TargetId,
        _pid: u32,
    ) -> HostFuture<'a, Result<bool, HostUnavailable>> {
        Box::pin(std::future::ready(Ok(false)))
    }

    /// Compare a prompt hook's session and optional agent label with local observations.
    fn receipt_session_match<'a>(
        &'a self,
        session_id: &'a str,
        agent: Option<&'a str>,
    ) -> HostFuture<'a, Result<ReceiptSessionMatch, HostUnavailable>> {
        Box::pin(async move {
            let sessions = self.native_sessions().await?;
            Ok(ReceiptSessionMatch::from_count(
                sessions
                    .iter()
                    .filter(|session| {
                        session.id == session_id
                            && agent.is_none_or(|agent| session.agent_label == agent)
                    })
                    .count(),
            ))
        })
    }

    /// Find a local socket owned by the current native target, if supported.
    fn native_socket<'a>(
        &'a self,
        _target: &'a TargetId,
    ) -> HostFuture<'a, Result<Option<NativeSocket>, HostUnavailable>> {
        Box::pin(std::future::ready(Ok(None)))
    }

    /// Find a native socket and report a value-free reason when it cannot be verified.
    fn native_socket_diagnostic<'a>(
        &'a self,
        target: &'a TargetId,
    ) -> HostFuture<'a, Result<NativeSocket, NativeRouteRejection>> {
        Box::pin(async move {
            self.native_socket(target)
                .await
                .map_err(|_| NativeRouteRejection::ObservationUnavailable)?
                .ok_or(NativeRouteRejection::SocketMissing)
        })
    }

    /// Read a native socket and its verified target identity together.
    fn native_socket_with_identity<'a>(
        &'a self,
        target: &'a TargetId,
    ) -> HostFuture<'a, Result<(NativeSocket, NativeSessionIdentity), NativeRouteRejection>> {
        Box::pin(async move {
            let socket = self.native_socket_diagnostic(target).await?;
            let sessions = self
                .native_sessions_at(target)
                .await
                .map_err(|_| NativeRouteRejection::ObservationUnavailable)?;
            let mut matches = sessions
                .into_iter()
                .filter(|session| session.target == *target);
            let identity = matches
                .next()
                .ok_or(NativeRouteRejection::AgentSessionMissing)?;
            if matches.next().is_some() {
                return Err(NativeRouteRejection::PaneMismatch);
            }
            Ok((socket, identity))
        })
    }

    /// Attempt one submission with a host-enforced session precondition.
    ///
    /// The precondition covers both text input and any submit action. Return
    /// uncertainty when input may have been sent and the outcome cannot be
    /// confirmed. Reconciliation belongs to the caller.
    fn submit<'a>(&'a self, submission: Submission<'a>) -> HostFuture<'a, SubmissionOutcome>;

    /// Submit on a terminal route pinned to the expected opaque window identity.
    ///
    /// Both the session and window preconditions must cover text input and the
    /// submit action. The window ID must be nonempty and at most 256 bytes.
    /// A separate lookup followed by an unguarded pane write cannot enforce
    /// this contract. Providers without a guarded route return `Unavailable`.
    fn submit_to_window<'a>(
        &'a self,
        submission: Submission<'a>,
        _expected_window_id: &'a str,
    ) -> HostFuture<'a, SubmissionOutcome> {
        let outcome = if Instant::now() >= submission.deadline {
            SubmissionOutcome::DefinitiveNonSubmission(NonSubmissionReason::DeadlineExpired)
        } else {
            SubmissionOutcome::Unavailable
        };
        Box::pin(std::future::ready(outcome))
    }

    /// Whether the host can start a fresh conversation with a seating notice.
    fn supports_seating_notice(&self) -> bool {
        false
    }

    /// Inspect a fresh window immediately before submitting the fixed seating notice once.
    fn submit_seating_notice<'a>(
        &'a self,
        _target: &'a TargetId,
        _window_id: &'a str,
        _notice: &'a str,
        _deadline: Instant,
    ) -> HostFuture<'a, SubmissionOutcome> {
        Box::pin(std::future::ready(SubmissionOutcome::Unavailable))
    }
}

impl<T: WorkerHost + ?Sized> WorkerHost for std::sync::Arc<T> {
    fn observe(&self) -> HostFuture<'_, Result<ObservationSubscription, HostUnavailable>> {
        (**self).observe()
    }

    fn window_id_at<'a>(
        &'a self,
        target: &'a TargetId,
    ) -> HostFuture<'a, Result<Option<String>, HostUnavailable>> {
        (**self).window_id_at(target)
    }

    fn supports_owned_observations(&self) -> bool {
        (**self).supports_owned_observations()
    }

    fn member_binding_at<'a>(
        &'a self,
        target: &'a TargetId,
        expected: Option<&'a SessionId>,
    ) -> HostFuture<'a, Result<Option<SessionId>, HostUnavailable>> {
        (**self).member_binding_at(target, expected)
    }

    fn native_sessions(
        &self,
    ) -> HostFuture<'_, Result<Vec<NativeSessionIdentity>, HostUnavailable>> {
        (**self).native_sessions()
    }

    fn native_sessions_at<'a>(
        &'a self,
        target: &'a TargetId,
    ) -> HostFuture<'a, Result<Vec<NativeSessionIdentity>, HostUnavailable>> {
        (**self).native_sessions_at(target)
    }

    fn capture_claude_hook_caller<'a>(
        &'a self,
        session: &'a str,
        peer_pid: u32,
    ) -> HostFuture<'a, Result<Option<ClaudeHookCaller>, HostUnavailable>> {
        (**self).capture_claude_hook_caller(session, peer_pid)
    }

    fn record_claude_clear_end(&self, session: &str, caller: &ClaudeHookCaller) {
        (**self).record_claude_clear_end(session, caller);
    }

    fn record_claude_clear<'a>(
        &'a self,
        session: &'a str,
        caller: &'a ClaudeHookCaller,
    ) -> HostFuture<'a, Result<(), HostUnavailable>> {
        (**self).record_claude_clear(session, caller)
    }

    fn verify_foreground_claude_prompt<'a>(
        &'a self,
        session: &'a str,
        caller: &'a ClaudeHookCaller,
    ) -> HostFuture<'a, Result<Option<ForegroundClaudePrompt>, HostUnavailable>> {
        (**self).verify_foreground_claude_prompt(session, caller)
    }

    fn confirm_foreground_claude_prompt<'a>(
        &'a self,
        prompt: &'a ForegroundClaudePrompt,
    ) -> HostFuture<'a, Result<bool, HostUnavailable>> {
        (**self).confirm_foreground_claude_prompt(prompt)
    }

    fn is_foreground_process<'a>(
        &'a self,
        target: &'a TargetId,
        pid: u32,
    ) -> HostFuture<'a, Result<bool, HostUnavailable>> {
        (**self).is_foreground_process(target, pid)
    }

    fn receipt_session_match<'a>(
        &'a self,
        session_id: &'a str,
        agent: Option<&'a str>,
    ) -> HostFuture<'a, Result<ReceiptSessionMatch, HostUnavailable>> {
        (**self).receipt_session_match(session_id, agent)
    }

    fn native_socket<'a>(
        &'a self,
        target: &'a TargetId,
    ) -> HostFuture<'a, Result<Option<NativeSocket>, HostUnavailable>> {
        (**self).native_socket(target)
    }

    fn native_socket_diagnostic<'a>(
        &'a self,
        target: &'a TargetId,
    ) -> HostFuture<'a, Result<NativeSocket, NativeRouteRejection>> {
        (**self).native_socket_diagnostic(target)
    }

    fn native_socket_with_identity<'a>(
        &'a self,
        target: &'a TargetId,
    ) -> HostFuture<'a, Result<(NativeSocket, NativeSessionIdentity), NativeRouteRejection>> {
        (**self).native_socket_with_identity(target)
    }

    fn submit<'a>(&'a self, submission: Submission<'a>) -> HostFuture<'a, SubmissionOutcome> {
        (**self).submit(submission)
    }

    fn submit_to_window<'a>(
        &'a self,
        submission: Submission<'a>,
        expected_window_id: &'a str,
    ) -> HostFuture<'a, SubmissionOutcome> {
        (**self).submit_to_window(submission, expected_window_id)
    }

    fn supports_seating_notice(&self) -> bool {
        (**self).supports_seating_notice()
    }

    fn submit_seating_notice<'a>(
        &'a self,
        target: &'a TargetId,
        window_id: &'a str,
        notice: &'a str,
        deadline: Instant,
    ) -> HostFuture<'a, SubmissionOutcome> {
        (**self).submit_seating_notice(target, window_id, notice, deadline)
    }
}

/// Activation or observation could not start on the host.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HostUnavailable;

impl fmt::Display for HostUnavailable {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        output.write_str("Host service is unavailable.")
    }
}

impl std::error::Error for HostUnavailable {}

/// An opaque target identifier scoped to the provider.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct TargetId(pub String);

/// Foreground processes observed in a pane of an authenticated terminal instance.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub struct TerminalForeground {
    /// The terminal peer PID and OS process birth stamp.
    pub instance: (u32, std::num::NonZeroU64),
    /// Process IDs reported in the foreground of the requested pane.
    pub pids: Vec<u32>,
}

/// Shell and foreground process IDs for the pane selected by the Windows caller.
#[cfg(windows)]
pub struct WindowsForeground {
    /// Shell PID reported for the requested pane.
    pub shell_pid: u32,
    /// Process IDs reported in the foreground of the requested pane.
    pub pids: Vec<u32>,
}

/// An opaque session identity usable as a submission precondition.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct SessionId(pub String);

/// A provider-verified native identity for a current observed binding.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NativeSessionIdentity {
    /// Pane containing the session.
    pub target: TargetId,
    /// The provider's existing opaque session binding.
    pub binding: SessionId,
    /// The agent runtime label reported by the provider.
    pub agent_label: String,
    /// The runtime-issued session ID, as reported by the native hook.
    pub id: String,
}

/// Trusted local process identities captured while a prompt hook was connected.
pub struct ClaudeHookCaller {
    pub ancestry: Vec<(u32, NonZeroU64)>,
}

/// Device, inode, creation seconds and nanoseconds for an open transcript.
pub type ClaudeTranscriptId = [u64; 4];

/// Live foreground identity and process start marker for a verified use hook.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ForegroundClaudePrompt {
    pub identity: NativeSessionIdentity,
    pub anchor_target: TargetId,
    pub anchor_binding: SessionId,
    pub anchor_process: (u32, NonZeroU64),
    pub anchor_transcript: Option<ClaudeTranscriptId>,
    pub transcript: Option<ClaudeTranscriptId>,
    pub process_id: u32,
    pub process_generation: NonZeroU64,
}

/// A fixed-code diagnostic for a rejected native route.
///
/// These reasons carry no input, credentials, paths, or session identifiers.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeRouteRejection {
    NoEligibleRoute,
    ObservationUnavailable,
    AgentSessionMissing,
    AgentSessionMismatch,
    AgentUnsupported,
    ExecutableMissing,
    PaneMissing,
    /// Pane observation returned inconsistent or ambiguous data.
    PaneMismatch,
    /// A verified native identity belongs to a different destination pane.
    DestinationPaneChanged,
    BindingMismatch,
    ForegroundMismatch,
    ForegroundCountMismatch,
    ForegroundEmpty,
    ForegroundMultiple,
    ForegroundIdentityMismatch,
    ForegroundChanged,
    WorkerIdentityUnavailable,
    ProcessUnavailable,
    ProcessUidMismatch,
    ProcessGenerationMismatch,
    SocketMissing,
    SocketChanged,
    SocketMetadataUnavailable,
    SocketPermissions,
    SocketConnectFailed,
    SocketNotWritable,
    PeerIdentityUnavailable,
    PeerUidMismatch,
    PeerPidMismatch,
    DeadlineExpired,
    NoBytesWritten,
    CodexThreadMissing,
}

impl NativeRouteRejection {
    /// The stable reason code for Worker logs.
    pub const fn code(self) -> &'static str {
        match self {
            Self::NoEligibleRoute => "no_eligible_native_route",
            Self::ObservationUnavailable => "observation_unavailable",
            Self::AgentSessionMissing => "agent_session_missing",
            Self::AgentSessionMismatch => "agent_session_mismatch",
            Self::AgentUnsupported => "agent_unsupported",
            Self::ExecutableMissing => "executable_missing",
            Self::CodexThreadMissing => "codex_thread_missing",
            Self::PaneMissing => "pane_missing",
            Self::PaneMismatch => "pane_mismatch",
            Self::DestinationPaneChanged => "destination_pane_changed",
            Self::BindingMismatch => "binding_mismatch",
            Self::ForegroundMismatch => "foreground_mismatch",
            Self::ForegroundCountMismatch | Self::ForegroundEmpty | Self::ForegroundMultiple => {
                "foreground_count_mismatch"
            }
            Self::ForegroundIdentityMismatch => "foreground_identity_mismatch",
            Self::ForegroundChanged => "foreground_changed",
            Self::WorkerIdentityUnavailable => "worker_identity_unavailable",
            Self::ProcessUnavailable => "process_unavailable",
            Self::ProcessUidMismatch => "process_uid_mismatch",
            Self::ProcessGenerationMismatch => "process_generation_mismatch",
            Self::SocketMissing => "socket_missing",
            Self::SocketChanged => "socket_changed",
            Self::SocketMetadataUnavailable => "socket_metadata_unavailable",
            Self::SocketPermissions => "socket_permissions",
            Self::SocketConnectFailed => "socket_connect_failed",
            Self::SocketNotWritable => "socket_not_writable",
            Self::PeerIdentityUnavailable => "peer_identity_unavailable",
            Self::PeerUidMismatch => "peer_uid_mismatch",
            Self::PeerPidMismatch => "peer_pid_mismatch",
            Self::DeadlineExpired => "deadline_expired",
            Self::NoBytesWritten => "no_bytes_written",
        }
    }
}

/// A local native socket discovered from a pane's foreground process.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NativeSocket {
    pub path: PathBuf,
    pub process_id: u32,
    /// Kernel-supplied process generation. Omit the socket if it cannot be read.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub process_generation: NonZeroU64,
    /// Session observed for this process generation and pane by the provider.
    #[cfg(target_os = "macos")]
    pub identity: NativeSessionIdentity,
}

/// A point-in-time view and its ordered continuation.
pub struct ObservationSubscription {
    pub initial: ObservationSnapshot,
    pub updates: Box<dyn ObservationUpdates>,
}

/// Updates ordered within a single subscription.
pub trait ObservationUpdates: Send {
    /// The last change completed a coherent refresh that changed pane or window identities.
    fn window_layout_changed(&self) -> bool {
        false
    }

    /// Ownership verified for this exact pane by this subscription.
    /// EOF or loss of the verified channel must cause an ordered change.
    fn owned_launch(&self, _target: &TargetId) -> Option<OwnedLaunch> {
        None
    }

    /// Whether the last reported session at this pane only supports existing placement.
    fn continuity_only(&self, _target: &TargetId) -> bool {
        false
    }

    /// The verified foreground process for the last reported pane.
    fn qualified_foreground_process(&self, _target: &TargetId) -> Option<(u32, NonZeroU64)> {
        None
    }

    /// Return the next change. Loss of continuity ends this subscription
    /// and the caller must obtain a fresh snapshot.
    fn next(&mut self) -> HostFuture<'_, Result<ObservationChange, ContinuityLost>>;
}

/// An owned launch observed independently of terminal session labels.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OwnedLaunch {
    pub provider: OwnedLaunchProvider,
    pub id: [u8; 16],
    /// The Worker connection under which the launch was verified.
    pub connection_generation: std::sync::Arc<str>,
    /// Whether the verified owner negotiated the local Task Delivery exchange.
    pub task_delivery_supported: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OwnedLaunchProvider {
    Codex,
}

/// An initial view of the host's panes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ObservationSnapshot {
    pub panes: Vec<PaneObservation>,
}

/// Structured host facts for a single pane.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PaneObservation {
    pub target: TargetId,
    /// The opaque identity of this window for its lifetime.
    pub window_id: Option<String>,
    pub label: Option<String>,
    pub session: Option<SessionObservation>,
}

/// Host-reported session facts for Worker normalization.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SessionObservation {
    pub id: SessionId,
    pub agent_label: Option<String>,
    pub activity: Option<String>,
}

/// A change to the pane view.
#[non_exhaustive]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ObservationChange {
    PaneUpdated(PaneObservation),
    PaneRemoved(TargetId),
}

/// Why a subscription requires a new snapshot.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ContinuityLost {
    Gap,
    Disconnected,
}

/// A request for one target, with an expected session for session-bound routes.
pub struct Submission<'a> {
    pub target: &'a TargetId,
    pub expected_session: &'a SessionId,
    pub text: &'a str,
    pub deadline: Instant,
}

/// The result of a single submission attempt.
#[non_exhaustive]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SubmissionOutcome {
    /// The route cannot enforce the precondition. No input was sent.
    Unavailable,
    /// The host confirmed handoff through the selected route.
    ConfirmedHandoff(HandoffEvidence),
    /// The host or provider established that no input or submit action ran.
    DefinitiveNonSubmission(NonSubmissionReason),
    /// Input may have been sent. The caller must reconcile the attempt.
    Uncertain,
}

/// Host confirmation details available to the provider.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HandoffEvidence {
    pub receipt_id: Option<String>,
    pub observed_at: Option<SystemTime>,
}

/// Evidence that the attempt ended before input.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NonSubmissionReason {
    SessionMismatch,
    DeadlineExpired,
    RejectedBeforeInput,
    /// The target window has no agent available for input.
    AgentMissing,
    /// The agent is waiting for a human response.
    AgentBlocked,
}
