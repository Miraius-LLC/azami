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
    let server = settings
        .server_url
        .as_ref()
        .ok_or_else(|| Failure::InvalidConfiguration {
            diagnostic: "Set server_url to the Formation server origin.".into(),
        })?;
    let origin = server.value.as_str();
    let credential = CredentialTarget::new(origin, CredentialScope::Client)
        .and_then(|target| credentials.resolve(&target, stdin, environment_token, interactive))
        .map_err(|error| Failure::InvalidConfiguration {
            diagnostic: error.to_string(),
        })?
        .ok_or_else(|| client_failure(ClientError::AuthenticationFailed))?;

    Client::new(
        origin,
        settings.unary_deadline_ms.value.get(),
        Credential::Client(credential.secret),
    )
    .map_err(client_failure)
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

fn client_failure(error: ClientError) -> Failure {
    Failure::OperatorConnection(error)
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
