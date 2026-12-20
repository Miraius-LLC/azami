//! Public contracts for azami's plugin hooks and Worker host services.

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub mod claude_process;
pub mod worker;
pub use worker::{
    ContinuityLost, HandoffEvidence, HostFuture, HostUnavailable, NonSubmissionReason,
    ObservationChange, ObservationSnapshot, ObservationSubscription, ObservationUpdates,
    PaneObservation, ProviderSettings, SessionId, SessionObservation, Submission,
    SubmissionOutcome, TargetId, WorkerHost, WorkerProvider,
};

/// Lower numbers run first. Ties run in registration order.
pub type Priority = i32;

/// Default priority, matching the WordPress convention.
pub const DEFAULT_PRIORITY: Priority = 10;

/// Event fired when the server finishes starting.
#[derive(Debug, Clone)]
pub struct ServerStarted {
    pub listen: String,
}

/// A callback registered for server startup.
pub type ServerStartedCallback = Box<dyn Fn(&ServerStarted) + Send + Sync>;

/// The hook registration interface supplied by azami.
pub trait HookRegistry {
    fn on_server_started(&mut self, priority: Priority, callback: ServerStartedCallback);
}

/// A named bundle of hook registrations.
pub trait Plugin: Send + Sync {
    /// Stable identifier for configuration and activation.
    fn name(&self) -> &'static str;

    /// Register callbacks once at startup.
    fn register(&self, hooks: &mut dyn HookRegistry);
}
