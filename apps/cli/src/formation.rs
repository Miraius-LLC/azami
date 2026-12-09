//! Client setup and command arguments for Formation operations.

use std::{
    ffi::OsString,
    hash::{BuildHasher, RandomState},
    io::{Read, Write},
    path::PathBuf,
    str::FromStr,
};

use azami_client::{
    ApplySeatingPlanRequest, Client, ClientError, Credential, EndRunRequest, ReadPickerViewRequest,
    ReadPickerViewResponse, SeatAdd, SeatTarget, SeatVacate, SeatingChange, StartRunRequest,
};
use azami_config::{
    CredentialKeyring, CredentialScope, CredentialStore, CredentialTarget, ResolvedSettings,
};

use azami_i18n::Language;
use clap::Subcommand;
use serde::Serialize;

use crate::{Failure, SuccessReport, formation_picker::target_by_label, write_json};

/// Build the shared client for a Formation invocation acting as the Operator.
///
/// The invocation supplies the resolved settings, the Client environment input,
/// and an explicit stdin reader when requested. The server authenticates the
/// Client credential and derives the actor for each Run operation.
///
/// # Errors
///
/// Returns the CLI failure for missing or invalid configuration, a missing or
/// unusable credential, or a rejected client endpoint.
pub fn operator_client<K: CredentialKeyring>(
    settings: &ResolvedSettings<'_>,
    credentials: &CredentialStore<K>,
    stdin: Option<&mut dyn Read>,
    environment_token: Option<OsString>,
    interactive: bool,
) -> Result<Client, Failure> {
    formation_client(
        settings,
        |origin| {
            let credential = CredentialTarget::new(origin, CredentialScope::Client)
                .and_then(|target| {
                    credentials.resolve(&target, stdin, environment_token, interactive)
                })
                .map_err(|error| Failure::InvalidConfiguration {
                    diagnostic: error.to_string(),
                })?
                .ok_or(Failure::OperatorConnection(
                    ClientError::AuthenticationFailed,
                ))?;
            Ok(Credential::Client(credential.secret))
        },
        Failure::OperatorConnection,
    )
}

/// Build the shared client from a Worker exchange for the resolved server.
///
/// The executable obtains the exchange result using a Worker connection to
/// the same origin in `settings`. A missing binding requires recovery through
/// the Worker before any Run command is sent.
///
/// # Errors
///
/// Returns a Member credential failure for a missing binding, a protocol
/// failure for a different credential scope, or the shared client failure.
pub fn member_client(
    settings: &ResolvedSettings<'_>,
    exchange: Result<Option<Credential>, ClientError>,
) -> Result<Client, Failure> {
    formation_client(
        settings,
        |_| match exchange.map_err(Failure::MemberConnection)? {
            Some(credential @ Credential::Member(_)) => Ok(credential),
            None => Err(Failure::MemberConnection(
                ClientError::MemberCredentialRejected,
            )),
            Some(_) => Err(Failure::MemberConnection(ClientError::ProtocolIncompatible)),
        },
        Failure::MemberConnection,
    )
}

fn formation_client(
    settings: &ResolvedSettings<'_>,
    select_credential: impl FnOnce(&str) -> Result<Credential, Failure>,
    map_error: fn(ClientError) -> Failure,
) -> Result<Client, Failure> {
    let server = settings
        .server_url
        .as_ref()
        .ok_or_else(|| Failure::InvalidConfiguration {
            diagnostic: "Set server_url to the Formation server origin.".into(),
        })?;
    let origin = server.value.as_str();
    let credential = select_credential(origin)?;
    Client::new(origin, settings.unary_deadline_ms.value.get(), credential).map_err(map_error)
}

/// End the selected Run using an already configured shared client.
///
/// The caller chooses the credential and command ID before dispatch.
pub async fn end_run(client: &Client, run: String, command_id: &str) -> Result<String, Failure> {
    client
        .end_run(EndRunRequest {
            command_id: command_id.to_owned(),
            run_id: run.clone(),
            ..Default::default()
        })
        .await
        .map(|reply| reply.run_id)
        .map_err(|error| Failure::RunEnd {
            error,
            retry_command: format!(
                "azami run end --run={} --command-id={}",
                shell_argument(&run),
                shell_argument(command_id)
            ),
        })
}

fn shell_argument(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

/// Write the successful result using the selected terminal language or JSON.
pub fn write_run_end_result(
    output: impl Write,
    run_id: &str,
    command_id: &str,
    json: bool,
    language: Language,
) -> Result<(), Failure> {
    write_run_result(output, run_id, command_id, json, language, "cli-run-ended")
}

fn write_run_result(
    mut output: impl Write,
    run_id: &str,
    command_id: &str,
    json: bool,
    language: Language,
    message_key: &str,
) -> Result<(), Failure> {
    #[derive(Serialize)]
    struct RunResult<'a> {
        command_id: &'a str,
        run_id: &'a str,
    }
    if json {
        return write_json(
            output,
            &SuccessReport {
                result: RunResult { command_id, run_id },
            },
        )
        .map_err(Failure::OutputFailed);
    }

    use crate::catalog::cached_product_catalog;
    use azami_i18n::MessageValue;
    let values = [
        ("run", MessageValue::Text(run_id)),
        ("command", MessageValue::Text(command_id)),
    ];
    let render = |language| {
        cached_product_catalog(language)?
            .render(message_key, &values)
            .ok()
    };
    let message = render(language)
        .or_else(|| render(Language::English))
        .unwrap_or_else(|| format!("{run_id} ({command_id})"));
    writeln!(output, "{message}").map_err(Failure::OutputFailed)
}

/// A desired seat identified by a Role, Member, and exact observed pane label.
#[derive(Debug, Clone)]
pub struct SeatSelection {
    role: String,
    member: String,
    label: String,
}

impl FromStr for SeatSelection {
    type Err = &'static str;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let invalid = "Expected ROLE=MEMBER@LABEL";
        let (role, selection) = value.split_once('=').ok_or(invalid)?;
        let (member, label) = selection.split_once('@').ok_or(invalid)?;
        if [role, member, label]
            .iter()
            .any(|part| part.trim().is_empty())
        {
            return Err(invalid);
        }
        Ok(Self {
            role: role.into(),
            member: member.into(),
            label: label.into(),
        })
    }
}

impl SeatSelection {
    fn resolve(
        self,
        view: &ReadPickerViewResponse,
        subcommand: &'static str,
    ) -> Result<SeatAdd, Failure> {
        let target = target_by_label(view, &self.label)
            .ok_or(Failure::InvalidSeatingSelection { subcommand })?;
        let session_id = target
            .session_id
            .ok_or(Failure::InvalidSeatingSelection { subcommand })?;
        let binding_revision = target
            .binding_revision
            .ok_or(Failure::InvalidSeatingSelection { subcommand })?;
        Ok(SeatAdd {
            role_id: self.role,
            member_id: self.member,
            target: SeatTarget {
                node_id: target.node_id,
                pane_id: target.pane_id,
                session_id,
                binding_revision,
                ..Default::default()
            }
            .into(),
            ..Default::default()
        })
    }
}

#[derive(Debug, Subcommand)]
pub enum RunSubcommand {
    /// Start a Run with its initial seating.
    Start {
        /// Read the Formation definition from this TOML file.
        #[arg(long, value_name = "FILE")]
        formation: PathBuf,
        /// Seat a Member in a Role at a unique current pane label. Repeat for each initial seat.
        #[arg(long = "seat", value_name = "ROLE=MEMBER@LABEL", required = true)]
        seats: Vec<SeatSelection>,
        /// Use a caller-chosen command ID.
        #[arg(long)]
        command_id: Option<String>,
    },
    /// Apply one confirmed seating plan to a Run.
    Seat {
        /// The Run to seat or end.
        #[arg(long)]
        run: String,
        /// Seat a Member in a Role at a unique current pane label. Repeat for each addition.
        #[arg(
            long = "seat",
            value_name = "ROLE=MEMBER@LABEL",
            required_unless_present = "vacate"
        )]
        seats: Vec<SeatSelection>,
        /// Vacate the current Member of this Role. Repeat for each removal.
        #[arg(long, value_name = "ROLE", required_unless_present = "seats")]
        vacate: Vec<String>,
        /// Use a caller-chosen command ID.
        #[arg(long)]
        command_id: Option<String>,
    },
    /// End a Run that satisfies the lifecycle's closure conditions.
    End {
        /// The Run to seat or end.
        #[arg(long)]
        run: String,
        /// Reuse the original command ID when retrying the same operation.
        #[arg(long)]
        command_id: Option<String>,
    },
}

impl RunSubcommand {
    /// Execute one lifecycle intent through the Operator's shared client.
    pub async fn execute(
        self,
        client: &Client,
        output: impl Write,
        json: bool,
        language: Language,
    ) -> Result<(), Failure> {
        let (run, command_id, message_key) = match self {
            Self::Start {
                formation,
                seats,
                command_id,
            } => {
                let id = command_id.unwrap_or_else(|| new_command_id("start"));
                let toml = std::fs::read_to_string(formation).map_err(Failure::FormationFile)?;
                (
                    start_run(client, &id, toml, seats).await?,
                    id,
                    "cli-run-started",
                )
            }
            Self::Seat {
                run,
                seats,
                vacate,
                command_id,
            } => {
                let id = command_id.unwrap_or_else(|| new_command_id("seat"));
                (
                    seat_run(client, &id, run, seats, vacate).await?,
                    id,
                    "cli-run-seated",
                )
            }
            Self::End { run, command_id } => {
                let id = command_id.unwrap_or_else(|| new_command_id("end"));
                (end_run(client, run, &id).await?, id, "cli-run-ended")
            }
        };
        write_run_result(output, &run, &command_id, json, language, message_key)
    }
}

fn new_command_id(operation: &str) -> String {
    let generator = RandomState::new();
    format!(
        "{operation}-{:016x}{:016x}",
        generator.hash_one((0_u8, std::process::id())),
        generator.hash_one((1_u8, std::time::SystemTime::now()))
    )
}

async fn start_run(
    client: &Client,
    command_id: &str,
    formation_toml: String,
    seats: Vec<SeatSelection>,
) -> Result<String, Failure> {
    let subcommand = "start";
    let view = picker_view(client, subcommand, None).await?;
    let initial_seats = seats
        .into_iter()
        .map(|seat| seat.resolve(&view, subcommand))
        .collect::<Result<_, _>>()?;
    client
        .start_run(StartRunRequest {
            command_id: command_id.into(),
            formation_toml,
            initial_seats,
            ..Default::default()
        })
        .await
        .map(|reply| reply.run_id)
        .map_err(|error| run_write_failure(error, subcommand, command_id))
}

async fn seat_run(
    client: &Client,
    command_id: &str,
    run: String,
    seats: Vec<SeatSelection>,
    vacate: Vec<String>,
) -> Result<String, Failure> {
    let subcommand = "seat";
    let view = picker_view(client, subcommand, Some(run.clone())).await?;
    let seating = view.seating.as_option().ok_or(Failure::OperatorConnection(
        ClientError::ProtocolIncompatible,
    ))?;
    let mut changes = Vec::with_capacity(seats.len() + vacate.len());
    for role in vacate {
        let member = seating
            .seats
            .iter()
            .find(|seat| seat.role_id == role)
            .ok_or(Failure::InvalidSeatingSelection { subcommand })?;
        changes.push(SeatingChange {
            action: SeatVacate {
                role_id: role,
                member_id: member.member_id.clone(),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        });
    }
    for seat in seats {
        changes.push(SeatingChange {
            action: seat.resolve(&view, subcommand)?.into(),
            ..Default::default()
        });
    }
    client
        .apply_seating_plan(ApplySeatingPlanRequest {
            command_id: command_id.into(),
            run_id: run,
            changes,
            seating_plan_revision: seating.seating_plan_revision.clone(),
            ..Default::default()
        })
        .await
        .map(|reply| reply.run_id)
        .map_err(|error| run_write_failure(error, subcommand, command_id))
}

async fn picker_view(
    client: &Client,
    subcommand: &'static str,
    run_id: Option<String>,
) -> Result<ReadPickerViewResponse, Failure> {
    client
        .read_picker_view(ReadPickerViewRequest {
            run_id,
            ..Default::default()
        })
        .await
        .map_err(|error| Failure::RunWrite {
            error,
            subcommand,
            command_id: None,
        })
}

fn run_write_failure(error: ClientError, subcommand: &'static str, command_id: &str) -> Failure {
    Failure::RunWrite {
        error,
        subcommand,
        command_id: Some(command_id.to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use azami_config::{Environment, Invocation, ResolveInputs, SecretString, resolve};

    use super::*;

    #[test]
    fn accepts_a_member_credential_at_the_resolved_server() {
        let environment = Environment::default();
        let invocation = Invocation {
            server_url: Some("https://formation.example.test".into()),
            ..Invocation::default()
        };
        let settings = resolve(ResolveInputs::default(), &environment, &invocation).unwrap();

        let credential = Credential::Member(SecretString::from("fixture-member"));
        assert!(member_client(&settings, Ok(Some(credential))).is_ok());
    }

    #[test]
    fn rejects_cleartext_remote_origin_for_a_member_credential() {
        let environment = Environment::default();
        let invocation = Invocation {
            server_url: Some("http://formation.example.test".into()),
            ..Invocation::default()
        };
        let settings = resolve(ResolveInputs::default(), &environment, &invocation).unwrap();
        let credential = Credential::Member(SecretString::from("fixture-member"));

        let failure = member_client(&settings, Ok(Some(credential)))
            .err()
            .unwrap();
        let report = failure.report();
        assert_eq!(report.code, "client_endpoint_rejected");
        assert!(!report.retry_safe);
        assert!(!report.message.contains("fixture-member"));
    }

    #[test]
    fn preserves_member_rejection_without_changing_the_credential_scope() {
        let environment = Environment::default();
        let invocation = Invocation {
            server_url: Some("https://formation.example.test".into()),
            ..Invocation::default()
        };
        let settings = resolve(ResolveInputs::default(), &environment, &invocation).unwrap();
        let failure = member_client(&settings, Err(ClientError::MemberCredentialRejected))
            .err()
            .unwrap();

        let report = failure.report();
        assert_eq!(report.code, "client_member_credential_rejected");
        assert_eq!(report.next_commands, ["azami worker --help"]);
        assert!(!report.retry_safe);
    }

    #[test]
    fn rejects_a_missing_binding_and_an_unexpected_credential_scope() {
        let environment = Environment::default();
        let invocation = Invocation {
            server_url: Some("https://formation.example.test".into()),
            ..Invocation::default()
        };
        let settings = resolve(ResolveInputs::default(), &environment, &invocation).unwrap();

        for (result, code, next) in [
            (
                Ok(None),
                "client_member_credential_rejected",
                "azami worker --help",
            ),
            (
                Ok(Some(Credential::Client(SecretString::from(
                    "fixture-client",
                )))),
                "client_protocol_incompatible",
                "azami --version",
            ),
            (
                Ok(Some(Credential::Worker(SecretString::from(
                    "fixture-worker",
                )))),
                "client_protocol_incompatible",
                "azami --version",
            ),
        ] {
            let failure = member_client(&settings, result).err().unwrap();
            let report = failure.report();
            assert_eq!(report.code, code);
            assert_eq!(report.next_commands, [next]);
            assert!(!report.retry_safe);
            assert!(!report.message.contains("fixture-"));
        }
    }
    #[test]
    fn a_rejected_worker_credential_guides_the_caller_to_worker_enrollment() {
        let environment = Environment::default();
        let invocation = Invocation {
            server_url: Some("https://formation.example.test".into()),
            ..Invocation::default()
        };
        let settings = resolve(ResolveInputs::default(), &environment, &invocation).unwrap();
        let failure = member_client(&settings, Err(ClientError::AuthenticationFailed))
            .err()
            .unwrap();

        let report = failure.report();
        assert_eq!(report.code, "client_authentication_failed");
        assert_eq!(report.next_commands, ["azami worker join --help"]);
        assert!(!report.retry_safe);
    }
}
