use std::fmt;

use serde::Serialize;
use thiserror::Error;

/// Failure categories shared by CLI commands.
#[derive(Debug, Error)]
pub enum Failure {
    #[error("{message}")]
    InvalidArguments {
        message: &'static str,
        next_command: &'static str,
    },
    #[error(
        "The server command failed. Check the server log and reuse the same server settings when following the next command."
    )]
    ServerFailed { migration_required: bool },
    #[error("The readiness probe failed. Check the server log and try again.")]
    ReadinessCheckFailed,
    #[error("{message}")]
    NotImplemented {
        message: &'static str,
        next_command: &'static str,
    },
    #[error("The check finished with a failing result.")]
    CheckFailed { next_command: String },
    #[error("Work timed out.")]
    Timeout { retry_command: String },
    #[error("Work stopped because resources were exhausted.")]
    ResourceExhausted { retry_command: String },
}

/// The shared diagnostic record for terminal output and serialization.
#[derive(Debug, Serialize)]
pub struct FailureReport<'a> {
    pub code: &'static str,
    pub message: String,
    pub retry_safe: bool,
    pub next_commands: [&'a str; 1],
    pub exit_code: u8,
}

impl Failure {
    /// Classify the failure and attach its next step.
    pub fn report(&self) -> FailureReport<'_> {
        let (code, retry_safe, next_command, exit_code) = match self {
            Self::InvalidArguments { next_command, .. } => {
                ("invalid_arguments", false, *next_command, 2)
            }
            Self::ServerFailed { migration_required } => {
                let next = if *migration_required {
                    "azami server migrate"
                } else {
                    "azami server --help"
                };
                ("server_failed", false, next, 1)
            }
            Self::ReadinessCheckFailed => {
                ("readiness_check_failed", true, "azami server --help", 4)
            }
            Self::NotImplemented { next_command, .. } => {
                ("not_implemented", false, *next_command, 69)
            }
            Self::CheckFailed { next_command } => ("check_failed", false, next_command.as_str(), 3),
            Self::Timeout { retry_command } => ("timeout", true, retry_command.as_str(), 124),
            Self::ResourceExhausted { retry_command } => {
                ("resource_exhausted", true, retry_command.as_str(), 75)
            }
        };

        FailureReport {
            code,
            message: self.to_string(),
            retry_safe,
            next_commands: [next_command],
            exit_code,
        }
    }
}

impl fmt::Display for FailureReport<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{}: {}\nretry_safe: {}",
            self.code, self.message, self.retry_safe
        )?;
        for command in &self.next_commands {
            write!(formatter, "\nnext: {command}")?;
        }
        Ok(())
    }
}
