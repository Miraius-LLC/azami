//! Optional integration setup at the executable's composition boundary.

use std::path::PathBuf;

use crate::HostFuture;

/// Setup lifecycle shared by initial setup and named integration management.
#[derive(Clone, Copy)]
pub enum Action {
    Enable,
    Disable,
    Remove,
}

impl Action {
    pub fn name(self) -> &'static str {
        match self {
            Self::Enable => "enable",
            Self::Disable => "disable",
            Self::Remove => "remove",
        }
    }

    pub fn enables(self) -> bool {
        matches!(self, Self::Enable)
    }
}

/// Distinguish initial selection from a named operation.
pub enum Selection {
    Automatic { enabled: Option<bool> },
    Explicit,
}

/// A selectable contribution with no associated writes yet.
pub struct Offer {
    pub label: &'static str,
    pub guide: &'static str,
    pub selected: bool,
    pub registration: Box<dyn Registration>,
}

pub trait Registration: Send + Sync {
    /// Apply only the selected external registration.
    fn apply(&self, action: Action, explicit: bool) -> HostFuture<'_, Result<Applied, Failure>>;
}

pub enum Applied {
    Managed,
    Disabled,
    Preserved { enabled: bool, next: String },
}

/// A plugin operation classified by the plugin without exposing child output.
#[derive(Debug, thiserror::Error)]
#[error("{reason}")]
pub struct Failure {
    pub path: PathBuf,
    pub inspect: bool,
    pub next: String,
    #[source]
    pub reason: Reason,
}

#[derive(Debug, thiserror::Error)]
pub enum Reason {
    #[error("The integration did not respond within {0} seconds.")]
    Timeout(u64),
    #[error("The integration returned {0}.")]
    Exit(std::process::ExitStatus),
    #[error("The integration could not connect to its service ({0}).")]
    Connection(std::process::ExitStatus),
    #[error("Invalid plugin status JSON at line {line}, column {column}.")]
    InvalidStatus { line: usize, column: usize },
    #[error("The integration could not access its target: {0}.")]
    Io(#[from] std::io::Error),
}
