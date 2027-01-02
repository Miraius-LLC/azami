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

    /// Accept the seats recorded before this Worker started, as in
    /// [`WorkerHost::seed_recorded_windows`].
    fn seed_recorded_windows(&self, _recorded: Vec<RecordedWindow>) {}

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

    /// Wait briefly for a session reported to one target. The result is an observation hint.
    fn wait_for_session<'a>(
        &'a self,
        _target: &'a TargetId,
        _agent: &'a str,
        _session: &'a str,
    ) -> HostFuture<'a, bool> {
        Box::pin(std::future::ready(false))
    }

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
    /// The canonical runtime ID, if the adapter identified it.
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

    /// Check whether the plugin has an enabled local registration without contacting the host.
    fn registered(
        &self,
        home: Option<&Path>,
        config: Option<&Path>,
    ) -> Result<bool, crate::HostUnavailable>;

    /// Locate the configured endpoint or detect that the adapter is absent.
    fn endpoint(
        &self,
        home: Option<&Path>,
        config: Option<&Path>,
        read_overrides: bool,
    ) -> Result<Option<WorkerEndpoint>, WorkerEndpointError>;

    /// Read the adapter-specific target of the current invocation.
    fn invoking_target(&self) -> Option<String>;

    /// Check endpoint responsiveness without subscribing or verifying targets.
    fn responds<'a>(&self, endpoint: &'a Path) -> HostFuture<'a, bool>;

    /// Check that the endpoint answers and, when requested, owns the current target.
    fn probe<'a>(
        &self,
        endpoint: &'a Path,
        expected_target: Option<&'a str>,
    ) -> HostFuture<'a, Result<bool, HostUnavailable>>;
}

/// Last observation of a local adapter endpoint by the Worker.
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
pub struct AdapterObservation {
    /// Endpoint that supplied the observation.
    pub endpoint: std::path::PathBuf,
    /// Whether an observation was available.
    pub available: bool,
    /// Time of the completed observation or detected disconnection.
    pub observed_at_unix_ms: u64,
}

/// A direct Message for the verified owner of a live conversation.
pub struct OwnedMessageSubmission<'a> {
    pub target: &'a TargetId,
    pub window: &'a str,
    pub session: &'a str,
    pub generation: &'a str,
    pub team: &'a str,
    pub member: &'a str,
    pub placement: &'a str,
    pub reference: &'a str,
    pub body: &'a str,
    pub read_only: bool,
    pub deadline: std::time::Instant,
}

/// An active provider's observation and guarded submission services.
pub trait WorkerHost: Send + Sync {
    /// Start a new subscription with its initial snapshot.
    fn observe(&self) -> HostFuture<'_, Result<ObservationSubscription, HostUnavailable>>;

    /// Accept the windows that the Server recorded before this Worker started.
    ///
    /// A caller without evidence passes [`RecordedProcess::Unknown`]. The host follows a
    /// conversation from an ended window, or from an open one once its process ends.
    fn seed_recorded_windows(&self, _recorded: Vec<RecordedWindow>) {}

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

    /// Submit through the live owner channel, without an alternate input route.
    fn submit_owned_message<'a>(
        &'a self,
        _message: OwnedMessageSubmission<'a>,
    ) -> HostFuture<'a, SubmissionOutcome> {
        Box::pin(std::future::ready(SubmissionOutcome::Unavailable))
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

    /// Confirm that the observed native session still has a foreground agent.
    /// An unavailable observation is distinct from an observed absence.
    fn native_session_is_foreground<'a>(
        &'a self,
        _identity: &'a NativeSessionIdentity,
    ) -> HostFuture<'a, Result<bool, HostUnavailable>> {
        Box::pin(std::future::ready(Err(HostUnavailable)))
    }

    /// Match a hook from an isolated Codex launch. None leaves ordinary providers in charge.
    fn native_codex_hook_matches<'a>(
        &'a self,
        _peer: u32,
        _session: &'a str,
    ) -> HostFuture<'a, Option<bool>> {
        Box::pin(std::future::ready(None))
    }

    /// Find a listener specific to a verified window and session, if the provider owns one.
    fn native_socket_for_window<'a>(
        &'a self,
        _identity: &'a NativeSessionIdentity,
        _window_id: &'a str,
    ) -> HostFuture<'a, Result<Option<NativeSocket>, NativeRouteRejection>> {
        Box::pin(std::future::ready(Ok(None)))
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

    /// Whether the host can deliver the first input to a window awaiting its conversation.
    fn supports_first_input(&self) -> bool {
        false
    }

    /// Inspect the expected fresh window and submit the first Delivery body once.
    fn submit_first_input<'a>(
        &'a self,
        _target: &'a TargetId,
        _window_id: &'a str,
        _body: &'a str,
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

    fn seed_recorded_windows(&self, recorded: Vec<RecordedWindow>) {
        (**self).seed_recorded_windows(recorded);
    }

    fn supports_owned_observations(&self) -> bool {
        (**self).supports_owned_observations()
    }

    fn submit_owned_message<'a>(
        &'a self,
        message: OwnedMessageSubmission<'a>,
    ) -> HostFuture<'a, SubmissionOutcome> {
        (**self).submit_owned_message(message)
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

    fn native_session_is_foreground<'a>(
        &'a self,
        identity: &'a NativeSessionIdentity,
    ) -> HostFuture<'a, Result<bool, HostUnavailable>> {
        (**self).native_session_is_foreground(identity)
    }

    fn native_codex_hook_matches<'a>(
        &'a self,
        peer: u32,
        session: &'a str,
    ) -> HostFuture<'a, Option<bool>> {
        (**self).native_codex_hook_matches(peer, session)
    }

    fn native_socket_for_window<'a>(
        &'a self,
        identity: &'a NativeSessionIdentity,
        window_id: &'a str,
    ) -> HostFuture<'a, Result<Option<NativeSocket>, NativeRouteRejection>> {
        (**self).native_socket_for_window(identity, window_id)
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

    fn supports_first_input(&self) -> bool {
        (**self).supports_first_input()
    }

    fn submit_first_input<'a>(
        &'a self,
        target: &'a TargetId,
        window_id: &'a str,
        body: &'a str,
        deadline: Instant,
    ) -> HostFuture<'a, SubmissionOutcome> {
        (**self).submit_first_input(target, window_id, body, deadline)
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
    /// The canonical runtime ID. An empty value indicates an unsupported runtime.
    pub agent_label: String,
    /// The runtime-issued session ID, as reported by the native hook.
    pub id: String,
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

    /// Whether more changes from the current coherent refresh are ready.
    fn refresh_has_pending_changes(&self) -> bool {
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

    /// The process that alone owns the last reported conversation at this pane.
    fn conversation_process(&self, target: &TargetId) -> Option<(u32, NonZeroU64)> {
        self.qualified_foreground_process(target)
    }

    /// The native conversation belonging to the same verified foreground report.
    fn foreground_claude_conversation(&self, _target: &TargetId) -> Option<&str> {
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
    /// Whether the verified owner can accept a direct Message.
    pub message_delivery_supported: bool,
    /// A previously verified launch in this window confirmed ended by the Worker.
    pub ended_launch_id: Option<[u8; 16]>,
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
    /// A Worker-verified alternate address of this live window.
    pub alternate_target_id: Option<String>,
    pub target: TargetId,
    pub kind: TargetKind,
    /// The opaque identity of this window for its lifetime.
    pub window_id: Option<String>,
    /// An opaque, Node-local grouping for display, when the host reports one.
    pub workspace_id: Option<String>,
    pub label: Option<String>,
    pub session: Option<SessionObservation>,
}

/// How the Worker established this target.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TargetKind {
    /// The target belongs to an attached terminal adapter.
    Adapter,
    /// The adapter identified a live agent that can be seated by window identity.
    AdapterWithWindowSeating,
    /// The Worker verified an operating-system terminal.
    NativeTerminal,
    /// The Worker verified this terminal's attachment to its shared agent server.
    AttachedSharedTerminal,
    /// The terminal remains live but its shared server connection is absent.
    DisconnectedSharedTerminal,
    /// The Worker verified a provider launch without a terminal.
    IndependentLaunch,
}

impl TargetKind {
    pub fn is_shared_terminal(self) -> bool {
        matches!(
            self,
            Self::AttachedSharedTerminal | Self::DisconnectedSharedTerminal
        )
    }
}

/// A previously verified window whose foreground launch has ended.
#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(
    any(target_os = "macos", target_os = "linux"),
    derive(serde::Deserialize, serde::Serialize)
)]
pub struct EndedWindow {
    /// Another binding verified for the live destination in this observation.
    pub destination_alias: Option<String>,
    pub pane_id: String,
    pub session_id: String,
    pub window_id: String,
}

/// What is known about the agent process that held a recorded window.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RecordedProcess {
    /// Nothing proves which process held the window, so nobody may follow it.
    Unknown,
    /// The terminal itself has ended.
    Ended,
    /// This launch held the window. It may have ended since.
    Started((u32, NonZeroU64)),
}

/// A seat that the Server recorded, with the evidence about its window.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RecordedWindow {
    pub window: EndedWindow,
    pub process: RecordedProcess,
    /// The agent's own conversation ID, when it differs from the published session.
    pub conversation: Option<String>,
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
/// Previously verified window of a conversation on this Worker.
pub struct WindowFollow(
    EndedWindow,
    Option<(u32, std::num::NonZeroU64)>,
    Option<Box<EndedWindow>>,
    /// The process came from a record, which may name only the terminal's shell.
    bool,
);

#[cfg(any(target_os = "macos", target_os = "linux"))]
impl WindowFollow {
    /// Seed tracking with a recorded window, unless nothing is known about its process.
    ///
    /// If only the shell of an open terminal is known, an agent that exits before this Worker
    /// sees it leaves the record in place until that shell closes or the seat moves again.
    pub fn from_record(recorded: RecordedWindow) -> Option<Self> {
        let process = match recorded.process {
            RecordedProcess::Unknown => return None,
            RecordedProcess::Ended => None,
            RecordedProcess::Started(process) => Some(process),
        };
        Some(Self(recorded.window, process, None, process.is_some()))
    }

    /// The old window whose absence must still be checked for this foreground.
    pub fn source(&self, process: (u32, std::num::NonZeroU64)) -> Option<&EndedWindow> {
        if self.1 == Some(process) {
            self.2.as_deref()
        } else {
            Some(&self.0)
        }
    }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
/// Advance one conversation only after the old foreground generation is known ended.
pub fn follow_window<K: Eq + std::hash::Hash>(
    history: &mut std::collections::HashMap<K, WindowFollow>,
    key: K,
    process: (u32, std::num::NonZeroU64),
    binding: impl FnOnce() -> EndedWindow,
    can_follow: bool,
    uid: u32,
) -> Option<Box<EndedWindow>> {
    use crate::unix_process::{LaunchState, launch_state};
    use std::collections::hash_map::Entry;
    if history.len() >= 512 && !history.contains_key(&key) {
        history.clear();
    }
    let WindowFollow(previous, previous_process, ended, recorded) = match history.entry(key) {
        Entry::Occupied(entry) => entry.into_mut(),
        Entry::Vacant(entry) => {
            entry.insert(WindowFollow(binding(), Some(process), None, false));
            return None;
        }
    };
    if *previous_process != Some(process) {
        let next = binding();
        if *recorded && *previous == next {
            // The same conversation in the recorded window names its real process.
            *previous_process = Some(process);
            *recorded = false;
            return None;
        }
        let changed_binding =
            previous.pane_id != next.pane_id || previous.session_id != next.session_id;
        // Within the same pane only the window is brought up to date, and no move is reported.
        if (changed_binding && !can_follow)
            || previous_process.is_some_and(|old| launch_state(old, uid) != LaunchState::Ended)
        {
            return None;
        }
        let old = std::mem::replace(previous, next);
        *previous_process = Some(process);
        *recorded = false;
        *ended = changed_binding.then(|| Box::new(old));
    } else {
        let current = binding();
        if previous.pane_id == current.pane_id && previous.window_id != current.window_id {
            // The host renamed the window of a running agent, so the earlier move is over.
            // At another address the agent is only seen differently, and its seat stays.
            *previous = current;
            *ended = None;
        }
    }
    ended.clone()
}

/// A conversation that ended in a terminal before the current one.
#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(
    any(target_os = "macos", target_os = "linux"),
    derive(serde::Deserialize, serde::Serialize)
)]
pub struct ReplacedConversation {
    pub window: EndedWindow,
    /// Its process ended too, rather than continuing with another conversation.
    pub launch_ended: bool,
}

/// What one terminal's foreground has shown. Its owner can save and restore it.
#[cfg(any(target_os = "macos", target_os = "linux"))]
#[derive(Clone, Debug, serde::Deserialize, Eq, PartialEq, serde::Serialize)]
pub struct WindowOccupant {
    pub process: (u32, std::num::NonZeroU64),
    pub conversation: EndedWindow,
    /// Conversations known to have ended here, oldest first.
    pub ended: Vec<ReplacedConversation>,
    /// Conversations the current launch left without proof, and earlier addresses
    /// of its own. They end with it.
    pub left: Vec<EndedWindow>,
    /// Launches first seen while an earlier one was still running.
    pub nested: Vec<(u32, std::num::NonZeroU64)>,
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
impl WindowOccupant {
    const MAX_ENDED: usize = 8;

    pub fn new(process: (u32, std::num::NonZeroU64), conversation: EndedWindow) -> Self {
        Self {
            process,
            conversation,
            ended: Vec::new(),
            left: Vec::new(),
            nested: Vec::new(),
        }
    }

    fn remember(&mut self, window: EndedWindow, launch_ended: bool) {
        self.ended
            .retain(|old| old.window.session_id != window.session_id);
        if self.ended.len() == Self::MAX_ENDED {
            self.ended.remove(0);
        }
        self.ended.push(ReplacedConversation {
            window,
            launch_ended,
        });
    }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
/// Return the conversations that ended in this terminal before the current one.
///
/// The earlier launch must be known ended before the new one is first seen. An
/// agent started from inside another therefore never follows it, even after the
/// outer agent ends. `can_switch` proves a change within one running launch.
/// `same_conversation` recognizes another address of one conversation.
pub fn replaced_conversations(
    terminals: &mut std::collections::HashMap<String, WindowOccupant>,
    terminal: String,
    process: (u32, std::num::NonZeroU64),
    conversation: EndedWindow,
    (can_switch, same_conversation): (bool, impl Fn(&str, &str) -> bool),
    uid: u32,
) -> Vec<ReplacedConversation> {
    use crate::unix_process::{LaunchState, launch_state};
    use std::collections::hash_map::Entry;
    if terminals.len() >= 512 && !terminals.contains_key(&terminal) {
        terminals.clear();
    }
    let occupant = match terminals.entry(terminal) {
        Entry::Occupied(entry) => entry.into_mut(),
        Entry::Vacant(entry) => {
            entry.insert(WindowOccupant::new(process, conversation));
            return Vec::new();
        }
    };
    let same_launch = occupant.process == process;
    if !same_launch {
        if occupant.nested.contains(&process) {
            return Vec::new();
        }
        match launch_state(occupant.process, uid) {
            LaunchState::Ended => {}
            LaunchState::Alive => {
                occupant
                    .nested
                    .retain(|launch| launch_state(*launch, uid) != LaunchState::Ended);
                occupant.nested.push(process);
                return Vec::new();
            }
            LaunchState::Unknown => return Vec::new(),
        }
        for old in &mut occupant.ended {
            old.launch_ended = true;
        }
        for left in std::mem::take(&mut occupant.left) {
            occupant.remember(left, true);
        }
        occupant.process = process;
    }
    let current = conversation.session_id.clone();
    let old = std::mem::replace(&mut occupant.conversation, conversation);
    if !same_launch {
        occupant.remember(old, true);
    } else if old.session_id != current {
        // Another address of the same conversation still ends with its launch.
        if can_switch && !same_conversation(&old.session_id, &current) {
            occupant.remember(old, false);
        } else {
            occupant
                .left
                .retain(|left| left.session_id != old.session_id);
            if occupant.left.len() == WindowOccupant::MAX_ENDED {
                occupant.left.remove(0);
            }
            occupant.left.push(old);
        }
    }
    occupant
        .ended
        .retain(|old| old.window.session_id != current);
    occupant.left.retain(|old| old.session_id != current);
    occupant.ended.clone()
}

/// Host-reported session facts with canonical runtime IDs.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SessionObservation {
    pub ended_predecessor: Option<Box<EndedWindow>>,
    /// The foreground terminal had no stopped job that could still own its former seat.
    pub window_rebind_verified: bool,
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
    /// A native observer verified hangup on this exact terminal instance.
    NativeWindowClosed(TargetId),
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
    /// Verified receiver of the native socket write, when available.
    pub socket_process: Option<String>,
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
