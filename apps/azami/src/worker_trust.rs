//! Provision the CA used by a Worker at one HTTPS origin.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use azami_cli::{Failure, Language, SuccessReport, TrustFailure, write_json};
use azami_client::{CaCertificates, Client, Credential};
use azami_config::{canonical_worker_origin, save_worker_trust};
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct TrustExport {
    result: TrustBundle,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct TrustBundle {
    origin: String,
    ca_pem: String,
}

pub(crate) fn export(
    config: Option<&Path>,
    server: &str,
    output: impl io::Write,
) -> Result<(), Failure> {
    let origin = https_origin(server).ok_or(TrustFailure::Origin)?;
    let config =
        azami_server::Config::load(config, None, None).map_err(|_| TrustFailure::Export)?;
    let path = config.tls_ca().ok_or(TrustFailure::Export)?;
    let pem = fs::read(path).map_err(|_| TrustFailure::Export)?;
    let ca = CaCertificates::from_pem(&pem).map_err(|_| TrustFailure::Export)?;
    let bundle = TrustBundle {
        origin,
        ca_pem: ca.to_pem(),
    };
    write_json(output, &TrustExport { result: bundle }).map_err(Failure::OutputFailed)
}

pub(crate) fn import(
    file: &Path,
    json: bool,
    language: Language,
    mut output: impl io::Write,
) -> Result<(), Failure> {
    #[cfg(not(windows))]
    Failure::require_local_protected_state("azami worker trust-import --help")?;
    let source = fs::read(file).map_err(|_| TrustFailure::Import)?;
    let exported: TrustExport =
        serde_json::from_slice(&source).map_err(|_| TrustFailure::Import)?;
    let bundle = exported.result;
    let origin = https_origin(&bundle.origin).ok_or(TrustFailure::Import)?;
    let ca =
        CaCertificates::from_pem(bundle.ca_pem.as_bytes()).map_err(|_| TrustFailure::Import)?;
    let path = slot(&origin).ok_or(TrustFailure::Save)?;
    save_worker_trust(&path, ca.to_pem().as_bytes()).map_err(|_| TrustFailure::Save)?;

    if json {
        write_json(
            output,
            &SuccessReport {
                result: serde_json::json!({"origin": origin}),
            },
        )
    } else {
        writeln!(
            output,
            "{} {origin}",
            azami_cli::service_message(language, "worker-trust-imported")
        )
    }
    .map_err(Failure::OutputFailed)
}

pub(crate) fn client(
    server: &str,
    deadline_ms: u64,
    credential: Credential,
) -> Result<Client, Failure> {
    let worker = matches!(credential, Credential::Worker(_));
    let client = Client::new(server, deadline_ms, credential).map_err(super::worker_failure)?;
    let trust = if worker {
        load_for_worker(server)
    } else {
        load(server)
    }?;
    match trust {
        Some(ca) => client.with_private_ca(ca).map_err(super::worker_failure),
        None => Ok(client),
    }
}

pub(crate) use azami_cli::provisioned_ca as load;

pub(crate) fn load_for_worker(origin: &str) -> Result<Option<CaCertificates>, TrustFailure> {
    #[cfg(not(windows))]
    return load(origin);

    #[cfg(windows)]
    {
        if https_origin(origin).is_none() {
            return Ok(None);
        }
        let path = slot(origin).ok_or(TrustFailure::Load)?;
        azami_config::load_worker_trust(&path)
            .map_err(|_| TrustFailure::Load)?
            .map(|pem| CaCertificates::from_pem(&pem).map_err(|_| TrustFailure::Load))
            .transpose()
    }
}

fn https_origin(server: &str) -> Option<String> {
    canonical_worker_origin(server).filter(|origin| origin.starts_with("https://"))
}

#[cfg(windows)]
fn slot(origin: &str) -> Option<PathBuf> {
    azami_config::windows_worker_trust_path(origin)
}

#[cfg(not(windows))]
fn slot(origin: &str) -> Option<PathBuf> {
    let xdg = std::env::var_os("XDG_CONFIG_HOME");
    let home = std::env::var_os("HOME");
    azami_config::worker_trust_path(
        xdg.as_deref().map(Path::new),
        home.as_deref().map(Path::new),
        origin,
    )
}
