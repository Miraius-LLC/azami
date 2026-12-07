use std::fmt;

use azami_client::{ClientError, RecoveryAction};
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
    #[error("{}", client_message(*error))]
    Client {
        error: ClientError,
        /// A caller-owned command that preserves the original intent and command ID.
        retry_command: Option<String>,
        inspect_command: Option<String>,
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
            Self::Client {
                error,
                retry_command,
                inspect_command,
            } => {
                let inspect = inspect_command
                    .as_deref()
                    .filter(|command| !command.trim().is_empty())
                    .unwrap_or("azami status");
                let (retry_safe, next) = match error.next_action() {
                    RecoveryAction::RetrySameOperation => match retry_command
                        .as_deref()
                        .filter(|command| !command.trim().is_empty())
                    {
                        Some(command) => (error.retry_safe(), command),
                        None => (false, inspect),
                    },
                    RecoveryAction::InspectOutcome => (false, inspect),
                    RecoveryAction::InspectConfiguration => (false, "azami config explain"),
                    RecoveryAction::RestoreEnrollment => (false, "azami setup"),
                    RecoveryAction::RestoreMember => (false, "azami status"),
                    RecoveryAction::UpdateClient => (false, "azami update"),
                    RecoveryAction::CheckVersion => (false, "azami --version"),
                };
                (error.code(), retry_safe, next, error.exit_code())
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

fn client_message(error: ClientError) -> &'static str {
    match error {
        ClientError::InvalidConfiguration => "The client settings are invalid.",
        ClientError::DeadlineExceeded => "The server call exceeded its deadline.",
        ClientError::Unavailable => "The server is temporarily unavailable.",
        ClientError::OutcomeUnknown => {
            "The server may have applied the command. Inspect its outcome."
        }
        ClientError::EndpointRejected => "The server origin was rejected.",
        ClientError::TlsFailed => "The server TLS connection could not be verified.",
        ClientError::AuthenticationFailed => "The server rejected the Client or Worker credential.",
        ClientError::ProtocolIncompatible => {
            "The server and client could not negotiate a compatible protocol."
        }
        ClientError::ServerErrorUnknown => "The server returned an unrecognized failure.",
        ClientError::MemberCredentialRejected => {
            "The server rejected the Member token. Ask the Worker to verify and restore the session binding."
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

#[cfg(test)]
mod tests;
