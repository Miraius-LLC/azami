use std::fmt;

use azami_client::{ClientError, RecoveryAction};
use azami_i18n::Language;
use serde::Serialize;
use thiserror::Error;

use crate::output::product_message;

/// Failure categories shared by CLI commands.
#[derive(Debug, Error)]
#[error("{}", self.report().message)]
pub enum Failure {
    InvalidArguments,
    InvalidMigrationOptions,
    InvalidConfiguration {
        diagnostic: String,
    },
    ServerFailed {
        migration_required: bool,
    },
    ReadinessCheckFailed,
    WorkerUnavailable,
    Worker {
        error: ClientError,
    },
    McpUnavailable,
    OutputFailed(#[source] std::io::Error),
    Client {
        error: ClientError,
        /// A caller-owned command that preserves the original intent and command ID.
        retry_command: Option<String>,
        inspect_command: Option<String>,
    },
    CheckFailed {
        next_command: String,
    },
    Timeout {
        retry_command: String,
    },
    ResourceExhausted {
        retry_command: String,
    },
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
    /// Classify the failure with the canonical English diagnostic.
    pub fn report(&self) -> FailureReport<'_> {
        self.terminal_report(Language::English)
    }

    /// Localize terminal prose without changing the machine-readable classification.
    pub fn terminal_report(&self, language: Language) -> FailureReport<'_> {
        let (code, retry_safe, next_command, exit_code) = match self {
            Self::InvalidArguments | Self::InvalidMigrationOptions => {
                let next = if matches!(self, Self::InvalidMigrationOptions) {
                    "azami server migrate --help"
                } else {
                    "azami --help"
                };
                ("invalid_arguments", false, next, 2)
            }
            Self::InvalidConfiguration { .. } => {
                ("invalid_configuration", false, "azami config explain", 78)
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
            Self::WorkerUnavailable | Self::McpUnavailable => {
                let next = if matches!(self, Self::WorkerUnavailable) {
                    "azami worker --help"
                } else {
                    "azami mcp --help"
                };
                ("not_implemented", false, next, 69)
            }
            Self::Worker { error } => {
                let next = match error.next_action() {
                    RecoveryAction::RestoreEnrollment => "azami worker join --help",
                    RecoveryAction::UpdateClient => "azami --version",
                    _ => "azami worker --help",
                };
                (error.code(), false, next, error.exit_code())
            }
            Self::OutputFailed(_) => ("output_failed", false, "azami --help", 74),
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
            message: self.message(code, language),
            retry_safe,
            next_commands: [next_command],
            exit_code,
        }
    }

    fn message(&self, code: &str, language: Language) -> String {
        let key = match self {
            Self::InvalidMigrationOptions => "cli-error-invalid-migrate-arguments".to_owned(),
            Self::WorkerUnavailable => "cli-error-worker-not-implemented".to_owned(),
            Self::McpUnavailable => "cli-error-mcp-not-implemented".to_owned(),
            _ => format!("cli-error-{}", code.replace('_', "-")),
        };
        let message = product_message(language, &key)
            .or_else(|| product_message(Language::English, &key))
            .unwrap_or_else(|| format!("Command failed ({code})."));
        match self {
            Self::InvalidConfiguration { diagnostic } => format!("{message} {diagnostic}"),
            _ => message,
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
