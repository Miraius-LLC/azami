//! Public contracts for azami's plugin hooks and Worker host services.

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub mod claude_process;
pub mod setup;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod terminal;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub use terminal::input_closed;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub mod unix_process;
#[cfg(windows)]
pub mod windows_process;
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

/// A skill contributed by a plugin. The host applies installation ownership rules.
pub struct SkillBundle {
    pub name: &'static str,
    pub markdown: &'static str,
    pub policy: &'static str,
}

/// A named bundle of hook registrations.
pub trait Plugin: Send + Sync {
    /// Stable identifier for configuration and activation.
    fn name(&self) -> &'static str;

    /// Declare bundled agent guidance for explicit installation by the host.
    fn skills(&self) -> &'static [SkillBundle] {
        &[]
    }

    /// Discover an optional setup contribution without writing files.
    fn setup(&self, _selection: setup::Selection) -> HostFuture<'_, Option<setup::Offer>> {
        Box::pin(async { None })
    }

    /// Register callbacks once at startup.
    fn register(&self, hooks: &mut dyn HookRegistry);
}
