//! Worker-side provider contracts.

use std::{
    fmt,
    future::Future,
    num::NonZeroU64,
    path::{Path, PathBuf},
    pin::Pin,
    time::{Instant, SystemTime},
};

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

/// An active provider's observation and guarded submission services.
pub trait WorkerHost: Send + Sync {
    /// Start a new subscription with its initial snapshot.
    fn observe(&self) -> HostFuture<'_, Result<ObservationSubscription, HostUnavailable>>;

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

    /// Request a fresh observation after a lifecycle hook from a local peer.
    fn claude_session_hint<'a>(&'a self, _target: &'a TargetId, _peer: u32) -> HostFuture<'a, ()> {
        Box::pin(std::future::ready(()))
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

    /// Verify that a known native agent process is still foreground in the target.
    fn is_foreground_process<'a>(
        &'a self,
        _target: &'a TargetId,
        _pid: u32,
    ) -> HostFuture<'a, Result<bool, HostUnavailable>> {
        Box::pin(std::future::ready(Ok(false)))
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

    /// Attempt one submission with a host-enforced session precondition.
    ///
    /// The precondition covers both text input and any submit action. Return
    /// uncertainty when input may have been sent and the outcome cannot be
    /// confirmed. Reconciliation belongs to the caller.
    fn submit<'a>(&'a self, submission: Submission<'a>) -> HostFuture<'a, SubmissionOutcome>;
}

impl<T: WorkerHost + ?Sized> WorkerHost for std::sync::Arc<T> {
    fn observe(&self) -> HostFuture<'_, Result<ObservationSubscription, HostUnavailable>> {
        (**self).observe()
    }

    fn member_binding_at<'a>(
        &'a self,
        target: &'a TargetId,
        expected: Option<&'a SessionId>,
    ) -> HostFuture<'a, Result<Option<SessionId>, HostUnavailable>> {
        (**self).member_binding_at(target, expected)
    }

    fn claude_session_hint<'a>(&'a self, target: &'a TargetId, peer: u32) -> HostFuture<'a, ()> {
        (**self).claude_session_hint(target, peer)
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

    fn is_foreground_process<'a>(
        &'a self,
        target: &'a TargetId,
        pid: u32,
    ) -> HostFuture<'a, Result<bool, HostUnavailable>> {
        (**self).is_foreground_process(target, pid)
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

    fn submit<'a>(&'a self, submission: Submission<'a>) -> HostFuture<'a, SubmissionOutcome> {
        (**self).submit(submission)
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
    #[cfg(target_os = "macos")]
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
    /// Return the next change. Loss of continuity ends this subscription
    /// and the caller must obtain a fresh snapshot.
    fn next(&mut self) -> HostFuture<'_, Result<ObservationChange, ContinuityLost>>;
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
    pub label: Option<String>,
    pub session: Option<SessionObservation>,
}

/// Host-reported session facts for Worker normalization.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SessionObservation {
    pub id: SessionId,
    pub agent_label: Option<String>,
    pub activity: Option<String>,
    /// This session can corroborate an existing placement but cannot seat or receive input.
    pub continuity_only: bool,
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

/// A request scoped to one target and one expected session.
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
    /// The host confirmed handoff to the expected session.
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
}
