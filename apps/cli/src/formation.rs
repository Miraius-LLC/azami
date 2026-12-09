//! Client setup for Formation operations.

use std::{ffi::OsString, io::Read};

use azami_client::{Client, ClientError, Credential};
use azami_config::{
    CredentialKeyring, CredentialScope, CredentialStore, CredentialTarget, ResolvedSettings,
};

use crate::Failure;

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
    let client_failure = |error| Failure::Client {
        error,
        retry_command: None,
        inspect_command: None,
    };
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
