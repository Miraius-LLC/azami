//! Client setup and command arguments for Formation operations.

use std::{
    ffi::OsString,
    io::{Read, Write},
};

use azami_client::{Client, ClientError, Credential, EndRunRequest};
use azami_config::{
    CredentialKeyring, CredentialScope, CredentialStore, CredentialTarget, ResolvedSettings,
};

use azami_i18n::{Language, MessageValue};
use clap::Subcommand;
use serde::Serialize;

use crate::{Failure, SuccessReport, catalog::cached_product_catalog, write_json};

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
        |_| match exchange.map_err(|error| match error {
            ClientError::AuthenticationFailed => Failure::Worker {
                error,
                retry_command: None,
            },
            error => member_connection_failure(error),
        })? {
            Some(credential @ Credential::Member(_)) => Ok(credential),
            None => Err(member_connection_failure(
                ClientError::MemberCredentialRejected,
            )),
            Some(_) => Err(member_connection_failure(ClientError::ProtocolIncompatible)),
        },
        member_connection_failure,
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

fn member_connection_failure(error: ClientError) -> Failure {
    Failure::Client {
        error,
        retry_command: None,
        inspect_command: None,
    }
}

/// Write the successful result using the selected terminal language or JSON.
pub fn write_run_end_result(
    mut output: impl Write,
    run_id: &str,
    command_id: &str,
    json: bool,
    language: Language,
) -> Result<(), Failure> {
    #[derive(Serialize)]
    struct EndedRun<'a> {
        command_id: &'a str,
        run_id: &'a str,
    }

    if json {
        return write_json(
            output,
            &SuccessReport {
                result: EndedRun { command_id, run_id },
            },
        )
        .map_err(Failure::OutputFailed);
    }

    let values = [
        ("run", MessageValue::Text(run_id)),
        ("command", MessageValue::Text(command_id)),
    ];
    let render = |language| {
        cached_product_catalog(language)?
            .render("cli-run-ended", &values)
            .ok()
    };
    let message = render(language)
        .or_else(|| render(Language::English))
        .unwrap_or_else(|| format!("{run_id} ({command_id})"));
    writeln!(output, "{message}").map_err(Failure::OutputFailed)
}

#[derive(Debug, Subcommand)]
pub enum RunSubcommand {
    /// End a Run that satisfies the lifecycle's closure conditions.
    End {
        /// The Run to end.
        #[arg(long)]
        run: String,
        /// Reuse the original command ID when retrying the same operation.
        #[arg(long)]
        command_id: Option<String>,
    },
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
        assert_eq!(report.next_commands, ["azami status"]);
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

        for (result, code) in [
            (Ok(None), "client_member_credential_rejected"),
            (
                Ok(Some(Credential::Client(SecretString::from(
                    "fixture-client",
                )))),
                "client_protocol_incompatible",
            ),
            (
                Ok(Some(Credential::Worker(SecretString::from(
                    "fixture-worker",
                )))),
                "client_protocol_incompatible",
            ),
        ] {
            let failure = member_client(&settings, result).err().unwrap();
            let report = failure.report();
            assert_eq!(report.code, code);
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
