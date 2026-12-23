use std::{
    fs,
    net::TcpListener,
    os::unix::fs::PermissionsExt as _,
    process::{Command, Stdio},
    sync::{Arc, Mutex},
};

use axum::{
    Router,
    body::{Body, Bytes},
    http::{HeaderMap, Response, header},
    routing::post,
};
use axum_server::tls_rustls::RustlsConfig;
use azami_client::{
    CaCertificates, Client, ClientError, Credential,
    code_enrollment::{
        AttemptLookup, CodeEnrollmentAttempt, CodeEnrollmentBearerProof, CodeEnrollmentCandidate,
        CodeEnrollmentClient, CodeEnrollmentProofRequest, CompleteCodeEnrollmentRequest,
        EnrollmentScope, State,
    },
};
use azami_config::{
    CredentialKeyring, CredentialScope, CredentialStore, CredentialTarget, KeyringError,
};
use azami_protocol::{
    CODE_ENROLLMENT_CAPABILITY,
    azami::v1::{
        CODE_ENROLLMENT_SERVICE_PREVIEW_SPEC, CODE_ENROLLMENT_SERVICE_START_SPEC,
        CodeEnrollmentRejection, HANDSHAKE_SERVICE_HANDSHAKE_SPEC, HandshakeRequest,
        HandshakeResponse, PeerCompatibility, PreviewCodeEnrollmentRequest,
        PreviewCodeEnrollmentResponse, StartCodeEnrollmentRequest, StartCodeEnrollmentResponse,
        code_enrollment_rejection, handshake_response, preview_code_enrollment_response,
        start_code_enrollment_response,
    },
};
use buffa::Message;
use secrecy::ExposeSecret as _;
use sha2::{Digest as _, Sha256};

use super::{FixtureCa, OPERATOR, Server, azami, import, success};

use crate::pairing_terminal::{Terminal, finish};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    Handshake,
    Start,
    Preview,
}

fn protobuf(message: &impl Message) -> Response<Body> {
    Response::builder()
        .header(header::CONTENT_TYPE, "application/proto")
        .body(Body::from(message.encode_to_vec()))
        .unwrap()
}

fn reject() -> Box<CodeEnrollmentRejection> {
    Box::new(CodeEnrollmentRejection {
        code: code_enrollment_rejection::Code::LookupRejected.into(),
        ..Default::default()
    })
}

fn enrollment_api(calls: &Arc<Mutex<Vec<Call>>>) -> Router {
    let handshake_calls = Arc::clone(calls);
    let start_calls = Arc::clone(calls);
    let preview_calls = Arc::clone(calls);
    let original_start = Arc::new(Mutex::new(None));
    Router::new()
        .route(
            HANDSHAKE_SERVICE_HANDSHAKE_SPEC.procedure,
            post(move |headers: HeaderMap, body: Bytes| async move {
                assert!(!headers.contains_key(header::AUTHORIZATION));
                let request = HandshakeRequest::decode_from_slice(&body).unwrap();
                assert!(
                    request
                        .peer
                        .capabilities
                        .iter()
                        .any(|id| id == CODE_ENROLLMENT_CAPABILITY)
                );
                assert!(request.worker.as_option().is_none());
                handshake_calls.lock().unwrap().push(Call::Handshake);
                protobuf(&HandshakeResponse {
                    peer: PeerCompatibility {
                        version: 1,
                        minimum_supported_version: 1,
                        capabilities: vec![CODE_ENROLLMENT_CAPABILITY.into()],
                        ..Default::default()
                    }
                    .into(),
                    outcome: Some(handshake_response::Outcome::NegotiatedVersion(1)),
                    ..Default::default()
                })
            }),
        )
        .route(
            CODE_ENROLLMENT_SERVICE_START_SPEC.procedure,
            post(move |headers: HeaderMap, body: Bytes| async move {
                assert!(!headers.contains_key(header::AUTHORIZATION));
                let request = StartCodeEnrollmentRequest::decode_from_slice(&body).unwrap();
                assert!(!request.start_id.is_empty());
                let [candidate] = request.candidates.as_slice() else {
                    panic!("login must request exactly one Node credential");
                };
                assert_eq!(candidate.scope.as_known(), Some(EnrollmentScope::Worker));
                start_calls.lock().unwrap().push(Call::Start);
                let mut original = original_start.lock().unwrap();
                if let Some(original) = original.as_ref() {
                    assert_eq!(original, &request);
                } else {
                    *original = Some(request);
                    return protobuf(&StartCodeEnrollmentResponse::default());
                }
                protobuf(&StartCodeEnrollmentResponse {
                    outcome: Some(start_code_enrollment_response::Outcome::Rejection(reject())),
                    ..Default::default()
                })
            }),
        )
        .route(
            CODE_ENROLLMENT_SERVICE_PREVIEW_SPEC.procedure,
            post(move |headers: HeaderMap, body: Bytes| async move {
                assert_eq!(headers[header::AUTHORIZATION], format!("Bearer {OPERATOR}"));
                let request = PreviewCodeEnrollmentRequest::decode_from_slice(&body).unwrap();
                assert_eq!(request.code, "fixture-code");
                preview_calls.lock().unwrap().push(Call::Preview);
                protobuf(&PreviewCodeEnrollmentResponse {
                    outcome: Some(preview_code_enrollment_response::Outcome::Rejection(
                        reject(),
                    )),
                    ..Default::default()
                })
            }),
        )
}

fn run(home: &std::path::Path, command: &str, origin: &str) -> (i32, String) {
    let approve = command == "approve";
    let mut terminal = Terminal::new();
    let mut diagnostics = Terminal::new();
    let mut child = Command::new(env!("CARGO_BIN_EXE_azami"));
    child
        .env_clear()
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join("config"))
        .env("XDG_DATA_HOME", home.join("data"))
        .args(["--lang", "en", command, origin])
        .stdin(terminal.slave.try_clone().unwrap())
        .stderr(diagnostics.slave.try_clone().unwrap())
        .stdout(Stdio::null());
    let mut child = child.spawn().unwrap();
    if approve {
        terminal.wait_hidden(&mut child);
        diagnostics.wait_output(&mut child, "Approval code:");
        terminal.send(b"fixture-code\n");
    }
    let output = finish(child);
    terminal.assert_restored();
    (output.status.code().unwrap(), diagnostics.output())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn imported_ca_authenticates_handshake_and_enrollment_at_the_exact_origin() {
    let home = tempfile::tempdir().unwrap();
    let ca = FixtureCa::new();
    let (certificate, key) = ca.leaf(false);
    let tls = RustlsConfig::from_pem(certificate.into_bytes(), key.into_bytes())
        .await
        .unwrap();
    let calls = Arc::new(Mutex::new(Vec::new()));
    let router = enrollment_api(&calls);
    let start = || {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let origin = format!("https://{}", listener.local_addr().unwrap());
        let server = axum_server::from_tcp_rustls(listener, tls.clone()).unwrap();
        let task = tokio::spawn(server.serve(router.clone().into_make_service()));
        (origin, task)
    };
    let (origin, server) = start();
    let (other_port, other_server) = start();
    let home = home.path();

    let (status, diagnostic) = run(home, "login", &origin);
    assert_eq!(status, 11, "{diagnostic}");
    assert!(
        diagnostic.contains("The server TLS connection could not be verified."),
        "{diagnostic}"
    );
    assert!(calls.lock().unwrap().is_empty());

    let bundle = serde_json::json!({"result":{"origin":origin,"ca_pem":ca.pem}});
    import(home, &bundle, &origin).await;
    let trust = azami_config::worker_trust_path(Some(&home.join("config")), None, &origin).unwrap();
    fs::set_permissions(&trust, fs::Permissions::from_mode(0o644)).unwrap();
    let (status, diagnostic) = run(home, "login", &origin);
    assert_eq!(status, 11, "{diagnostic}");
    assert!(diagnostic.contains("trust_load_failed"), "{diagnostic}");
    assert!(calls.lock().unwrap().is_empty());
    fs::set_permissions(&trust, fs::Permissions::from_mode(0o600)).unwrap();

    let (status, diagnostic) = run(home, "login", &other_port);
    assert_eq!(status, 11, "{diagnostic}");
    assert!(
        diagnostic.contains("The server TLS connection could not be verified."),
        "{diagnostic}"
    );
    assert!(calls.lock().unwrap().is_empty());

    let (status, diagnostic) = run(home, "login", &format!("{origin}/"));
    assert_eq!(status, 9, "{diagnostic}");
    assert!(
        diagnostic.contains("client_outcome_unknown"),
        "{diagnostic}"
    );
    assert_eq!(*calls.lock().unwrap(), [Call::Handshake, Call::Start]);

    let (status, diagnostic) = run(home, "login", &origin);
    assert_eq!(status, 5, "{diagnostic}");

    CredentialStore::new(Some(home.join("data/azami/credentials")), FileOnly)
        .save_client(&origin, OPERATOR.into())
        .unwrap();
    let (status, diagnostic) = run(home, "approve", &origin);
    assert_eq!(status, 5, "{diagnostic}");
    assert_eq!(
        *calls.lock().unwrap(),
        [
            Call::Handshake,
            Call::Start,
            Call::Handshake,
            Call::Start,
            Call::Handshake,
            Call::Preview,
        ]
    );

    server.abort();
    other_server.abort();
}

pub(super) struct FileOnly;
impl CredentialKeyring for FileOnly {
    fn read(&self, _: &CredentialTarget) -> Result<Option<secrecy::SecretString>, KeyringError> {
        Err(KeyringError::Unavailable)
    }

    fn write(&self, _: &CredentialTarget, _: &secrecy::SecretString) -> Result<(), KeyringError> {
        Err(KeyringError::Unavailable)
    }
}

#[tokio::test]
async fn an_operator_enrolled_over_private_tls_can_read_teams_with_the_normal_cli() {
    let scratch = tempfile::tempdir().unwrap();
    let home = scratch.path().join("operator");
    fs::create_dir(&home).unwrap();
    let ca = FixtureCa::new();
    let server = Server::start(&scratch.path().join("server"), &ca, false).await;
    let origin = &server.origin;
    let store = CredentialStore::new(Some(home.join("data/azami/credentials")), FileOnly);
    let cli = || {
        let mut command = azami(&home);
        command.env("AZAMI_SERVER_URL", origin).stdin(Stdio::null());
        command
    };
    let missing = cli()
        .args(["team", "list", "--operator"])
        .output()
        .await
        .unwrap();
    assert_eq!(missing.status.code(), Some(12));
    let report: serde_json::Value = serde_json::from_slice(&missing.stderr).unwrap();
    assert_eq!(report["diagnostic"]["reason"], "missing_local_credential");
    let bundle = serde_json::json!({"result":{"origin":origin,"ca_pem":ca.pem}});
    import(&home, &bundle, origin).await;

    let client = CodeEnrollmentClient::new(origin, 4_000)
        .unwrap()
        .with_private_ca(CaCertificates::from_pem(ca.pem.as_bytes()).unwrap())
        .unwrap();
    let denied = azami(&home)
        .env("AZAMI_SERVER_URL", origin)
        .env("AZAMI_TOKEN", super::BOOTSTRAP)
        .args(["team", "list", "--operator"])
        .output()
        .await
        .unwrap();
    assert!(!denied.status.success());
    let candidate = "fixture-enrolled-operator-bearer";
    activate_enrollment(
        &client,
        &server,
        "registered-operator-team-list",
        &[(EnrollmentScope::Client, candidate)],
    )
    .await;

    store.save_client(origin, candidate.into()).unwrap();
    let target = CredentialTarget::new(origin, CredentialScope::Client).unwrap();
    assert_eq!(
        store.resolve(&target).unwrap().unwrap().source,
        azami_config::CredentialSource::ProtectedFile
    );
    let member = cli().args(["team", "list"]).output().await.unwrap();
    assert_eq!(member.status.code(), Some(15));
    let report: serde_json::Value = serde_json::from_slice(&member.stderr).unwrap();
    assert_eq!(report["code"], "client_member_credential_rejected");

    let other = Server::start(&scratch.path().join("other"), &ca, false).await;
    store.save_client(&other.origin, candidate.into()).unwrap();
    let tls_refusal = cli()
        .env("AZAMI_SERVER_URL", &other.origin)
        .args(["team", "list", "--operator"])
        .output()
        .await
        .unwrap();
    assert_eq!(tls_refusal.status.code(), Some(11));
    let report: serde_json::Value = serde_json::from_slice(&tls_refusal.stderr).unwrap();
    assert_eq!(report["code"], "client_tls_failed");

    let read = success(
        cli()
            .args(["team", "list", "--operator"])
            .output()
            .await
            .unwrap(),
    );
    assert_eq!(read["result"]["teams"], serde_json::json!([]));
    let worker_bearer = "fixture-enrolled-member-exchange-worker";
    let worker = activate_enrollment(
        &client,
        &server,
        "registered-member-exchange-worker",
        &[(EnrollmentScope::Worker, worker_bearer)],
    )
    .await;
    let trusted = |credential| {
        Client::new(origin, 4_000, credential)
            .unwrap()
            .with_private_ca(CaCertificates::from_pem(ca.pem.as_bytes()).unwrap())
            .unwrap()
    };
    assert_eq!(
        trusted(Credential::Client(super::BOOTSTRAP.into()))
            .connect()
            .await,
        Err(ClientError::RemoteAuthenticationRejected)
    );
    let enrolled = trusted(Credential::Worker(worker_bearer.into()));
    assert!(enrolled.member_credential_exchange().await.is_ok());
    let unregistered = trusted(Credential::Worker("fixture-unknown-worker".into()));
    assert_eq!(
        unregistered.member_credential_exchange().await.err(),
        Some(ClientError::RemoteAuthenticationRejected)
    );
    success(
        cli()
            .args([
                "worker",
                "revoke",
                origin,
                worker.effects[0].node_id.as_deref().unwrap(),
            ])
            .output()
            .await
            .unwrap(),
    );
    assert_eq!(
        enrolled.member_credential_exchange().await.err(),
        Some(ClientError::RemoteAuthenticationRejected)
    );
    let revoked = success(
        cli()
            .args(["operator", "revoke-self"])
            .output()
            .await
            .unwrap(),
    );
    let id = revoked["result"]["credential_id"].as_str().unwrap();
    let status = success(
        azami(&home)
            .args(["server", "admin", "client-status", origin, id, "--config"])
            .arg(&server.config)
            .output()
            .await
            .unwrap(),
    );
    assert_eq!(status["result"]["status"], "revoked");
    let denied = cli()
        .args(["team", "list", "--operator"])
        .output()
        .await
        .unwrap();
    assert_eq!(denied.status.code(), Some(12));
    let report: serde_json::Value = serde_json::from_slice(&denied.stderr).unwrap();
    assert_eq!(report["diagnostic"]["reason"], "remote_credential_rejected");

    let replacement = "fixture-recovered-operator-bearer";
    activate_enrollment(
        &client,
        &server,
        "recovered-operator-team-list",
        &[(EnrollmentScope::Client, replacement)],
    )
    .await;
    store.save_client(origin, replacement.into()).unwrap();
    let read = success(
        cli()
            .args(["team", "list", "--operator"])
            .output()
            .await
            .unwrap(),
    );
    assert_eq!(read["result"]["teams"], serde_json::json!([]));
}

pub(super) async fn activate_enrollment(
    client: &CodeEnrollmentClient,
    server: &Server,
    start_id: &str,
    candidates: &[(EnrollmentScope, &str)],
) -> CodeEnrollmentAttempt {
    let requester_proof = vec![41; 32];
    let started = client
        .start(
            StartCodeEnrollmentRequest {
                start_id: start_id.into(),
                requester_proof: requester_proof.clone(),
                candidates: candidates
                    .iter()
                    .map(|&(scope, bearer)| CodeEnrollmentCandidate {
                        scope: scope.into(),
                        bearer_digest: Sha256::digest(bearer).to_vec(),
                        ..Default::default()
                    })
                    .collect(),
                ..Default::default()
            },
            None,
        )
        .await
        .unwrap();
    use azami_server::enrollment_admin::{self, Request, Response};
    let config = azami_server::Config::load(Some(&server.config), None, None).unwrap();
    let code = started.code.unwrap().expose_secret().to_owned();
    let Response::Preview(preview) = enrollment_admin::request(&config, Request::Preview { code })
        .await
        .unwrap()
    else {
        panic!("expected a preview through the local administration socket")
    };
    assert_eq!(preview.attempt.origin, server.origin);
    let decision = enrollment_admin::request(
        &config,
        Request::Decide {
            handle: preview.handle,
            phrase: started
                .verification_phrase
                .map(|phrase| phrase.expose_secret().to_owned()),
        },
    )
    .await
    .unwrap();
    assert!(matches!(decision, Response::Attempt(attempt)
        if attempt.state == azami_storage::code_enrollment::State::Approved));
    let active = client
        .complete(CompleteCodeEnrollmentRequest {
            proof: CodeEnrollmentProofRequest {
                attempt: Some(AttemptLookup::AttemptId(started.attempt.attempt_id)),
                requester_proof,
                ..Default::default()
            }
            .into(),
            candidates: candidates
                .iter()
                .map(|&(scope, bearer)| CodeEnrollmentBearerProof {
                    scope: scope.into(),
                    bearer: bearer.as_bytes().to_vec(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(active.state.as_known(), Some(State::Active));
    active
}

#[tokio::test]
async fn both_login_spellings_reuse_the_same_node_credential_without_a_client() {
    let scratch = tempfile::tempdir_in("/tmp").unwrap();
    let home = scratch.path().join("requester");
    fs::create_dir_all(&home).unwrap();
    let ca = FixtureCa::new();
    let server = Server::start(&scratch.path().join("server"), &ca, false).await;
    let origin = &server.origin;
    let bundle = serde_json::json!({"result":{"origin":origin,"ca_pem":ca.pem}});
    import(&home, &bundle, origin).await;
    let client = CodeEnrollmentClient::new(origin, 4_000)
        .unwrap()
        .with_private_ca(CaCertificates::from_pem(ca.pem.as_bytes()).unwrap())
        .unwrap();
    let bearer = "fixture-saved-worker-bearer-value";
    activate_enrollment(
        &client,
        &server,
        "login-saved-worker",
        &[(EnrollmentScope::Worker, bearer)],
    )
    .await;
    let store = CredentialStore::new(Some(home.join("data/azami/credentials")), FileOnly);
    let worker = CredentialTarget::new(origin, CredentialScope::Worker).unwrap();
    store.save_enrollment(&worker, Ok(bearer.into())).unwrap();
    for with_worker in [false, true] {
        let request_home = home.clone();
        let request_origin = origin.clone();
        let output = tokio::task::spawn_blocking(move || {
            let mut terminal = Terminal::new();
            let mut command = super::azami_command(&request_home);
            command
                .env_remove("AZAMI_TOKEN")
                .args(["--lang", "en", "login", &request_origin]);
            if with_worker {
                command.arg("--with-worker");
            }
            let child = command
                .stdin(terminal.slave.try_clone().unwrap())
                .stderr(terminal.slave.try_clone().unwrap())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            (finish(child), terminal.output())
        })
        .await
        .unwrap();
        assert!(output.0.status.success(), "{output:?}");
        assert!(output.1.contains("Registration is ready"), "{output:?}");
        assert!(store.pending_enrollment(origin).unwrap().is_none());
        assert_eq!(
            store
                .resolve(&worker)
                .unwrap()
                .unwrap()
                .secret
                .expose_secret(),
            bearer
        );
        let client = CredentialTarget::new(origin, CredentialScope::Client).unwrap();
        assert!(store.resolve(&client).unwrap().is_none());
        assert_eq!(
            azami_config::load_worker_origin(&home.join("config/azami/worker-origin")).unwrap(),
            *origin
        );
    }
}

#[tokio::test]
async fn setup_resumes_the_worker_from_active_combined_enrollment_with_an_operator_override() {
    let scratch = tempfile::tempdir_in("/tmp").unwrap();
    let home = scratch.path().join("requester");
    let bin = home.join("bin");
    fs::create_dir_all(&bin).unwrap();
    fs::write(bin.join("claude"), "#!/bin/sh\nexit 1\n").unwrap();
    fs::set_permissions(bin.join("claude"), fs::Permissions::from_mode(0o755)).unwrap();

    let ca = FixtureCa::new();
    let server = Server::start(&scratch.path().join("server"), &ca, false).await;
    let origin = &server.origin;
    let bundle = serde_json::json!({"result":{"origin":origin,"ca_pem":ca.pem}});
    import(&home, &bundle, origin).await;
    let client = CodeEnrollmentClient::new(origin, 4_000)
        .unwrap()
        .with_private_ca(CaCertificates::from_pem(ca.pem.as_bytes()).unwrap())
        .unwrap();
    let operator_bearer = "fixture-combined-operator-bearer-value";
    let worker_bearer = "fixture-combined-worker-bearer-value";
    let start_id = "resume-combined-worker";
    let active = activate_enrollment(
        &client,
        &server,
        start_id,
        &[
            (EnrollmentScope::Client, operator_bearer),
            (EnrollmentScope::Worker, worker_bearer),
        ],
    )
    .await;
    let config = home.join("config/azami/config.toml");
    fs::write(&config, format!("version = 1\nserver_url = '{origin}'\n")).unwrap();

    // The Client was saved previously. The Worker still needs local promotion.
    let store = CredentialStore::new(Some(home.join("data/azami/credentials")), FileOnly);
    store.save_client(origin, operator_bearer.into()).unwrap();
    let effects: Vec<_> = active
        .effects
        .iter()
        .map(|effect| {
            serde_json::json!({
                "worker": effect.scope.as_known() == Some(EnrollmentScope::Worker),
                "node_id": effect.node_id,
                "credential_id": effect.credential_id,
            })
        })
        .collect();
    let pending = serde_json::json!({
        "scopes": "Both", "replace": false, "start_id": start_id,
        "proof": null, "operator": operator_bearer, "worker": worker_bearer,
        "replace_node": null, "attempt_id": active.attempt_id, "effects": effects,
        "complete_started": true, "active": true
    });
    store
        .lock_pending_enrollment(origin)
        .unwrap()
        .save(&pending.to_string().into())
        .unwrap();
    let worker = CredentialTarget::new(origin, CredentialScope::Worker).unwrap();
    assert!(store.resolve(&worker).unwrap().is_none());

    let plan = success(
        azami(&home)
            .env("PATH", &bin)
            .env("AZAMI_TOKEN", OPERATOR)
            .args(["setup", "--yes", "--agent", "claude"])
            .output()
            .await
            .unwrap(),
    );
    assert_eq!(
        plan["result"]["registration_commands"],
        serde_json::json!([format!("azami login '{origin}' --with-worker")])
    );
    assert_eq!(
        plan["result"]["registration_diagnostics"][0]["code"],
        "enrollment_credential_override"
    );

    let requester_home = home.clone();
    let origin_arg = origin.clone();
    let output = tokio::task::spawn_blocking(move || {
        let mut terminal = Terminal::new();
        let child = super::azami_command(&requester_home)
            .env("AZAMI_TOKEN", OPERATOR)
            .args(["--lang", "en", "login", &origin_arg, "--with-worker"])
            .stdin(terminal.slave.try_clone().unwrap())
            .stderr(terminal.slave.try_clone().unwrap())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let output = finish(child);
        (output.status, terminal.output())
    })
    .await
    .unwrap();
    assert_eq!(output.0.code(), Some(78), "{}", output.1);
    assert!(
        output.1.contains("legacy_operator_token_configured"),
        "{}",
        output.1
    );
    assert!(store.resolve(&worker).unwrap().is_none());
    assert!(store.pending_enrollment(origin).unwrap().is_some());
    let requester_home = home.clone();
    let origin_arg = origin.clone();
    let output = tokio::task::spawn_blocking(move || {
        let terminal = Terminal::new();
        let child = super::azami_command(&requester_home)
            .env_remove("AZAMI_TOKEN")
            .args(["--lang", "en", "login", &origin_arg, "--with-worker"])
            .stdin(terminal.slave.try_clone().unwrap())
            .stderr(terminal.slave.try_clone().unwrap())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        finish(child)
    })
    .await
    .unwrap();
    assert!(output.status.success(), "{output:?}");
    let worker_value = store.resolve(&worker).unwrap().unwrap();
    assert!(worker_value.secret.expose_secret() == worker_bearer);
    assert_eq!(
        azami_config::load_worker_origin(&home.join("config/azami/worker-origin")).unwrap(),
        *origin
    );
    let operator = CredentialTarget::new(origin, CredentialScope::Client).unwrap();
    let operator_value = store.resolve(&operator).unwrap().unwrap();
    assert!(operator_value.secret.expose_secret() == operator_bearer);
    assert!(store.pending_enrollment(origin).unwrap().is_none());
}

#[tokio::test]
async fn pending_worker_join_refuses_before_redisplaying_the_code_after_changing_server() {
    use azami_config::{OsKeyring, load_worker_origin, save_worker_origin};

    let scratch = tempfile::tempdir_in("/tmp").unwrap();
    let home = scratch.path().join("requester");
    let bin = home.join("bin");
    fs::create_dir_all(&bin).unwrap();
    fs::write(bin.join("claude"), "#!/bin/sh\nexit 1\n").unwrap();
    fs::set_permissions(bin.join("claude"), fs::Permissions::from_mode(0o755)).unwrap();
    let ca = FixtureCa::new();
    let first = Server::start(&scratch.path().join("first"), &ca, false).await;
    let second = Server::start(&scratch.path().join("second"), &ca, false).await;
    let trust = |origin: &str| serde_json::json!({"result":{"origin":origin, "ca_pem":ca.pem}});
    for server in [&first, &second] {
        import(&home, &trust(&server.origin), &server.origin).await;
    }

    let spawn_join = |home: &std::path::Path, origin: &str, terminal: &Terminal| {
        super::azami_command(home)
            .args(["--lang", "en", "worker", "join", origin, "--code"])
            .stdin(terminal.slave.try_clone().unwrap())
            .stderr(terminal.slave.try_clone().unwrap())
            .stdout(Stdio::null())
            .spawn()
            .unwrap()
    };
    let first_home = home.clone();
    let first_origin = first.origin.clone();
    tokio::task::spawn_blocking(move || {
        let mut terminal = Terminal::new();
        let mut child = spawn_join(&first_home, &first_origin, &terminal);
        let prompt = terminal.wait_output(&mut child, "Waiting for approval.");
        assert!(prompt.contains("Approval code "));
        child.kill().unwrap();
        child.wait().unwrap();
    })
    .await
    .unwrap();

    let store = CredentialStore::new(Some(home.join("data/azami/credentials")), OsKeyring);
    let pending = store.pending_enrollment(&first.origin).unwrap().unwrap();
    let client = CodeEnrollmentClient::new(&second.origin, 4_000)
        .unwrap()
        .with_private_ca(CaCertificates::from_pem(ca.pem.as_bytes()).unwrap())
        .unwrap();
    let bearer = "fixture-worker-at-second-server-bearer";
    activate_enrollment(
        &client,
        &second,
        "worker-at-second-server",
        &[(EnrollmentScope::Worker, bearer)],
    )
    .await;
    let worker = CredentialTarget::new(&second.origin, CredentialScope::Worker).unwrap();
    store.save_enrollment(&worker, Ok(bearer.into())).unwrap();
    let saved_origin = home.join("config/azami/worker-origin");
    save_worker_origin(&saved_origin, &second.origin).unwrap();

    let setup = success(
        azami(&home)
            .env("PATH", bin)
            .env("AZAMI_SERVER_URL", &first.origin)
            .args(["setup", "--yes", "--agent", "claude"])
            .output()
            .await
            .unwrap(),
    );
    assert_eq!(
        setup["result"]["registration_commands"],
        serde_json::json!([])
    );
    assert_eq!(
        setup["result"]["registration_diagnostics"][0]["code"],
        "enrollment_worker_origin_changed"
    );

    let retry_home = home.clone();
    let retry_origin = first.origin.clone();
    let (status, diagnostic) = tokio::task::spawn_blocking(move || {
        let mut terminal = Terminal::new();
        let child = spawn_join(&retry_home, &retry_origin, &terminal);
        (finish(child).status, terminal.output())
    })
    .await
    .unwrap();
    assert_eq!(status.code(), Some(5), "{diagnostic}");
    assert!(
        diagnostic.contains("enrollment_worker_origin_changed"),
        "{diagnostic}"
    );
    assert!(!diagnostic.contains("Approval code"), "{diagnostic}");
    assert!(
        store
            .pending_enrollment(&first.origin)
            .unwrap()
            .unwrap()
            .expose_secret()
            == pending.expose_secret()
    );
    assert_eq!(load_worker_origin(&saved_origin).unwrap(), second.origin);
}

#[tokio::test]
async fn worker_can_forget_a_stale_credential_and_join_a_fresh_ledger() {
    use azami_server::enrollment_admin::{self, Request, Response};

    let scratch = tempfile::tempdir_in("/tmp").unwrap();
    let home = scratch.path().join("requester");
    fs::create_dir(&home).unwrap();
    let ca = FixtureCa::new();
    let server = Server::start(&scratch.path().join("server"), &ca, false).await;
    let origin = &server.origin;
    let bundle = serde_json::json!({"result":{"origin":origin,"ca_pem":ca.pem}});
    import(&home, &bundle, origin).await;

    let store = CredentialStore::new(Some(home.join("data/azami/credentials")), FileOnly);
    let stale = "fixture-worker-bearer-from-the-previous-ledger";
    let worker = CredentialTarget::new(origin, CredentialScope::Worker).unwrap();
    let other = CredentialTarget::new("https://127.0.0.1:1", CredentialScope::Worker).unwrap();
    store.save_enrollment(&worker, Ok(stale.into())).unwrap();
    store.save_enrollment(&other, Ok(stale.into())).unwrap();
    store
        .save_client(origin, "fixture-client-bearer".into())
        .unwrap();
    let client_target = CredentialTarget::new(origin, CredentialScope::Client).unwrap();
    let saved_origin = home.join("config/azami/worker-origin");
    azami_config::save_worker_origin(&saved_origin, origin).unwrap();

    let spawn_join = |home: &std::path::Path, origin: &str, terminal: &Terminal, replace: bool| {
        let mut command = super::azami_command(home);
        command.args(["--lang", "en", "worker", "join", origin, "--code"]);
        if replace {
            command.arg("--replace");
        }
        command
            .stdin(terminal.slave.try_clone().unwrap())
            .stderr(terminal.slave.try_clone().unwrap())
            .stdout(Stdio::null())
            .spawn()
            .unwrap()
    };
    let replace_home = home.clone();
    let replace_origin = origin.clone();
    let (status, diagnostic) = tokio::task::spawn_blocking(move || {
        let mut terminal = Terminal::new();
        let child = spawn_join(&replace_home, &replace_origin, &terminal, true);
        (finish(child).status, terminal.output())
    })
    .await
    .unwrap();
    assert_eq!(status.code(), Some(12), "{diagnostic}");
    assert!(
        diagnostic.contains("client_authentication_failed"),
        "{diagnostic}"
    );
    assert!(
        diagnostic.contains(&format!("next: azami worker forget '{origin}'")),
        "{diagnostic}"
    );
    assert!(!diagnostic.contains("Approval code"), "{diagnostic}");
    assert!(store.resolve(&worker).unwrap().is_some());

    let forgotten = success(
        azami(&home)
            .args(["worker", "forget", &format!("{origin}/")])
            .output()
            .await
            .unwrap(),
    );
    let next = format!("azami worker join '{origin}' --code");
    assert_eq!(forgotten["result"]["origin"], *origin);
    assert_eq!(forgotten["result"]["next_command"], next);
    assert!(store.resolve(&worker).unwrap().is_none());
    assert!(store.resolve(&other).unwrap().is_some());
    assert!(store.resolve(&client_target).unwrap().is_some());
    assert_eq!(
        azami_config::load_worker_origin(&saved_origin).unwrap(),
        *origin
    );

    let config = azami_server::Config::load(Some(&server.config), None, None).unwrap();
    let runtime = tokio::runtime::Handle::current();
    let fresh_home = home.clone();
    let fresh_origin = origin.clone();
    let output = tokio::task::spawn_blocking(move || {
        let mut terminal = Terminal::new();
        let mut child = spawn_join(&fresh_home, &fresh_origin, &terminal, false);
        let prompt = terminal.wait_output(&mut child, "Waiting for approval.");
        let value = |prefix| {
            prompt
                .lines()
                .find_map(|line| line.trim().strip_prefix(prefix))
                .unwrap()
                .to_owned()
        };
        let code = value("Approval code ");
        let phrase = value("Verification phrase ");
        runtime.block_on(async {
            let Response::Preview(preview) =
                enrollment_admin::request(&config, Request::Preview { code })
                    .await
                    .unwrap()
            else {
                panic!("expected an enrollment preview");
            };
            let approved = enrollment_admin::request(
                &config,
                Request::Decide {
                    handle: preview.handle,
                    phrase: Some(phrase),
                },
            )
            .await
            .unwrap();
            assert!(matches!(approved, Response::Attempt(attempt)
                if attempt.state == azami_storage::code_enrollment::State::Approved));
        });
        finish(child)
    })
    .await
    .unwrap();
    assert!(output.status.success(), "{output:?}");
    let enrolled = store.resolve(&worker).unwrap().unwrap();
    assert!(enrolled.secret.expose_secret() != stale);
    let worker_client = Client::new(origin, 4_000, Credential::Worker(enrolled.secret))
        .unwrap()
        .with_private_ca(CaCertificates::from_pem(ca.pem.as_bytes()).unwrap())
        .unwrap();
    assert!(
        !worker_client
            .inspect_worker_enrollment()
            .await
            .unwrap()
            .node_id
            .is_empty()
    );
}
