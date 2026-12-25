use std::{
    fs,
    net::TcpListener,
    os::unix::fs::PermissionsExt as _,
    process::{Command, Stdio},
    sync::{Arc, Mutex},
    time::Duration,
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
        CODE_ENROLLMENT_SERVICE_START_SPEC, CodeEnrollmentRejection,
        HANDSHAKE_SERVICE_HANDSHAKE_SPEC, HandshakeRequest, HandshakeResponse, PeerCompatibility,
        StartCodeEnrollmentRequest, StartCodeEnrollmentResponse, code_enrollment_rejection,
        handshake_response, start_code_enrollment_response,
    },
};
use buffa::Message;
use secrecy::ExposeSecret as _;
use sha2::{Digest as _, Sha256};
use tokio::time::timeout;

use super::{FixtureCa, Server, azami, import, success};

use crate::pairing_terminal::Terminal;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    Handshake,
    Start,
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
                    panic!("setup registration must request exactly one Node credential");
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
}

fn run(home: &std::path::Path, args: &[&str]) -> (i32, String) {
    let terminal = Terminal::new();
    let mut diagnostics = Terminal::new();
    let mut child = Command::new(env!("CARGO_BIN_EXE_azami"));
    child
        .env_clear()
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join("config"))
        .env("XDG_DATA_HOME", home.join("data"))
        .args(["--lang", "en"])
        .args(args)
        .stdin(terminal.slave.try_clone().unwrap())
        .stderr(diagnostics.slave.try_clone().unwrap())
        .stdout(Stdio::null());
    if home.join("trusted.pem").is_file() {
        child.env("SSL_CERT_FILE", home.join("trusted.pem"));
    }
    let child = child.spawn().unwrap();
    let (output, diagnostic) = diagnostics.finish_capturing(child);
    terminal.assert_restored();
    (output.status.code().unwrap(), diagnostic)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn system_roots_authenticate_handshake_and_enrollment() {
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
    let home = home.path();

    let old_trust = home.join("config/azami/worker-trust");
    fs::create_dir_all(&old_trust).unwrap();
    let fingerprint = hex::encode(Sha256::digest(&origin));
    fs::write(old_trust.join(format!("{fingerprint}.pem")), &ca.pem).unwrap();

    let (status, diagnostic) = run(home, &["node", "add", &origin]);
    assert_eq!(status, 11, "{diagnostic}");
    assert!(
        diagnostic.contains("The server TLS connection could not be verified.")
            && diagnostic.contains("SSL_CERT_FILE")
            && diagnostic.contains("next: azami node add --help"),
        "{diagnostic}"
    );
    assert!(calls.lock().unwrap().is_empty());

    let bundle = serde_json::json!({"result":{"origin":origin,"ca_pem":ca.pem}});
    import(home, &bundle, &origin);
    let (status, diagnostic) = run(home, &["node", "add", &format!("{origin}/")]);
    assert_eq!(status, 9, "{diagnostic}");
    assert!(
        diagnostic.contains("client_outcome_unknown"),
        "{diagnostic}"
    );
    assert_eq!(*calls.lock().unwrap(), [Call::Handshake, Call::Start]);

    let (status, diagnostic) = run(home, &["node", "add", &origin]);
    assert_eq!(status, 5, "{diagnostic}");

    let (status, diagnostic) = run(home, &["approve", &origin]);
    assert_eq!(status, 2, "{diagnostic}");
    assert_eq!(
        *calls.lock().unwrap(),
        [Call::Handshake, Call::Start, Call::Handshake, Call::Start]
    );

    server.abort();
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
async fn only_an_enrolled_worker_can_exchange_member_credentials_over_private_tls() {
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
    let bundle = serde_json::json!({"result":{"origin":origin,"ca_pem":ca.pem}});
    import(&home, &bundle, origin);
    let client = CodeEnrollmentClient::new(origin, 4_000)
        .unwrap()
        .with_private_ca(CaCertificates::from_pem(ca.pem.as_bytes()).unwrap())
        .unwrap();
    let candidate = "fixture-enrolled-operator-bearer";
    let storage = azami_storage::Storage::connect(&server.database)
        .await
        .unwrap();
    let id = "credential:retained";
    azami_storage::test_fixtures::seed_enrolled_client(
        &storage,
        id,
        origin,
        &Sha256::digest(candidate).into(),
    )
    .await
    .unwrap();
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

    let removed = cli()
        .args(["team", "list", "--operator"])
        .output()
        .await
        .unwrap();
    assert_eq!(removed.status.code(), Some(2), "{removed:?}");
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
    assert_eq!(
        trusted(Credential::Client(candidate.into()))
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
        azami(&home)
            .args([
                "server",
                "node",
                "delete",
                worker.effects[0].node_id.as_deref().unwrap(),
                "--config",
            ])
            .arg(&server.config)
            .output()
            .await
            .unwrap(),
    );
    assert_eq!(
        enrolled.member_credential_exchange().await.err(),
        Some(ClientError::RemoteAuthenticationRejected)
    );
    for retired in ["revoke-client", "client-status"] {
        let rejected = azami(&home)
            .args(["server", "admin", retired, id, "--config"])
            .arg(&server.config)
            .output()
            .await
            .unwrap();
        assert_eq!(rejected.status.code(), Some(2), "{rejected:?}");
    }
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
async fn repeated_setup_registration_reuses_the_same_node_credential_without_a_client() {
    let scratch = tempfile::tempdir_in("/tmp").unwrap();
    let home = scratch.path().join("requester");
    fs::create_dir_all(&home).unwrap();
    let ca = FixtureCa::new();
    let server = Server::start(&scratch.path().join("server"), &ca, false).await;
    let origin = &server.origin;
    let bundle = serde_json::json!({"result":{"origin":origin,"ca_pem":ca.pem}});
    import(&home, &bundle, origin);
    let client = CodeEnrollmentClient::new(origin, 4_000)
        .unwrap()
        .with_private_ca(CaCertificates::from_pem(ca.pem.as_bytes()).unwrap())
        .unwrap();
    let bearer = "fixture-saved-worker-bearer-value";
    let registration = activate_enrollment(
        &client,
        &server,
        "login-saved-worker",
        &[(EnrollmentScope::Worker, bearer)],
    )
    .await;
    let store = CredentialStore::new(Some(home.join("data/azami/credentials")), FileOnly);
    let worker = CredentialTarget::new(origin, CredentialScope::Worker).unwrap();
    store.save_enrollment(&worker, Ok(bearer.into())).unwrap();
    for _ in 0..2 {
        let request_home = home.clone();
        let request_origin = origin.clone();
        let output = tokio::task::spawn_blocking(move || {
            let mut terminal = Terminal::new();
            let mut command = super::azami_command(&request_home);
            command.env_remove("AZAMI_TOKEN").args([
                "--lang",
                "en",
                "node",
                "add",
                &request_origin,
            ]);
            let child = command
                .stdin(terminal.slave.try_clone().unwrap())
                .stderr(terminal.slave.try_clone().unwrap())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            terminal.finish_capturing(child)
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
    let saved_origin = home.join("config/azami/worker-origin");
    let different = "https://127.0.0.1:1";
    let previous = CredentialTarget::new(different, CredentialScope::Worker).unwrap();
    store
        .save_enrollment(&previous, Ok("fixture-previous-worker".into()))
        .unwrap();
    azami_config::save_worker_origin(&saved_origin, different).unwrap();
    let config = saved_origin.with_file_name("config.toml");
    let settings = |server: &str| format!("version = 1\nserver_url = '{server}'\n");
    fs::write(&config, settings(different)).unwrap();
    let add = format!("azami node add '{origin}'");
    let mut next_commands = Vec::new();
    let wrong_ca = FixtureCa::new();
    for (trusted, bundle) in [
        (
            false,
            serde_json::json!({"result":{"origin":origin,"ca_pem":wrong_ca.pem}}),
        ),
        (true, bundle.clone()),
    ] {
        // The wrong root would cause a TLS error if the old registration were tried.
        import(&home, &bundle, origin);
        let output = azami(&home)
            .env("AZAMI_SERVER_URL", different)
            .args(["node", "add", origin])
            .output()
            .await
            .unwrap();
        assert_eq!(
            output.status.code(),
            Some(5),
            "trusted={trusted}: {output:?}"
        );
        let failure: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
        assert_eq!(failure["code"], "enrollment_worker_origin_changed");
        assert!(
            failure["message"]
                .as_str()
                .unwrap()
                .contains("AZAMI_SERVER_URL")
        );
        assert!(
            failure["message"]
                .as_str()
                .unwrap()
                .contains(config.to_str().unwrap())
        );
        assert_eq!(
            failure["next_commands"],
            serde_json::json!(["azami node delete", add])
        );
        next_commands =
            serde_json::from_value::<Vec<String>>(failure["next_commands"].clone()).unwrap();
        assert!(store.pending_enrollment(origin).unwrap().is_none());
        assert_eq!(
            azami_config::load_worker_origin(&saved_origin).unwrap(),
            different
        );
    }
    store.forget_worker(origin).unwrap();
    for (language, instruction) in [
        ("en", "for the requested Server"),
        ("ja", "切り替え先を指定して"),
    ] {
        let output = tokio::process::Command::from(super::azami_command(&home))
            .env("AZAMI_SERVER_URL", different)
            .args(["--lang", language, "node", "add", origin])
            .output()
            .await
            .unwrap();
        assert_eq!(output.status.code(), Some(5), "{output:?}");
        let message = String::from_utf8(output.stderr).unwrap();
        for expected in [instruction, "AZAMI_SERVER_URL", config.to_str().unwrap()] {
            assert!(message.contains(expected), "{message}");
        }
        assert!(
            message.ends_with(&format!("next: azami node delete\nnext: {add}\n")),
            "{message}"
        );
    }
    let output = azami(&home)
        .args(["node", "add", origin])
        .output()
        .await
        .unwrap();
    assert_eq!(output.status.code(), Some(5), "{output:?}");
    let failure: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(failure["code"], "enrollment_worker_origin_changed");
    store.save_enrollment(&worker, Ok(bearer.into())).unwrap();

    let deleted = success(
        azami(&home)
            .args(next_commands[0].split_whitespace().skip(1))
            .output()
            .await
            .unwrap(),
    );
    assert_eq!(deleted["result"]["next_command"], "azami node add --help");
    assert!(store.resolve(&previous).unwrap().is_none());
    assert_eq!(fs::read_to_string(&config).unwrap(), settings(different));
    let blocked = azami(&home)
        .env("AZAMI_SERVER_URL", different)
        .args(["node", "add", origin])
        .output()
        .await
        .unwrap();
    assert_eq!(blocked.status.code(), Some(2), "{blocked:?}");
    let failure: serde_json::Value = serde_json::from_slice(&blocked.stderr).unwrap();
    assert_eq!(failure["code"], "enrollment_origin_mismatch");
    assert!(
        failure["message"]
            .as_str()
            .unwrap()
            .contains(config.to_str().unwrap())
    );
    assert!(
        failure["message"]
            .as_str()
            .unwrap()
            .contains("AZAMI_SERVER_URL")
    );
    fs::write(&config, settings(origin)).unwrap();
    let next_origin = next_commands[1].strip_prefix("azami node add '").unwrap();
    success(
        azami(&home)
            .env_remove("AZAMI_SERVER_URL")
            .args(["node", "add", next_origin.strip_suffix('\'').unwrap()])
            .output()
            .await
            .unwrap(),
    );
    assert!(store.pending_enrollment(origin).unwrap().is_none());
    assert_eq!(
        azami_config::load_worker_origin(&saved_origin).unwrap(),
        *origin
    );
    let saved = store.resolve(&worker).unwrap().unwrap().secret;
    assert_eq!(saved.expose_secret(), bearer);
    let verified = Client::new(origin, 4_000, Credential::Worker(saved))
        .unwrap()
        .with_private_ca(CaCertificates::from_pem(ca.pem.as_bytes()).unwrap())
        .unwrap()
        .inspect_worker_enrollment()
        .await
        .unwrap();
    assert_eq!(
        Some(verified.node_id.as_str()),
        registration.effects[0].node_id.as_deref()
    );
}

#[tokio::test]
async fn pending_worker_registration_refuses_before_redisplaying_the_code_after_changing_server() {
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
        import(&home, &trust(&server.origin), &server.origin);
    }

    let spawn_join = |home: &std::path::Path, origin: &str, terminal: &Terminal| {
        super::azami_command(home)
            .args(["--lang", "en", "node", "add", origin])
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
        let (output, diagnostic) = terminal.finish_capturing(child);
        (output.status, diagnostic)
    })
    .await
    .unwrap();
    assert_eq!(status.code(), Some(5), "{diagnostic}");
    assert!(
        diagnostic.contains("enrollment_worker_origin_changed"),
        "{diagnostic}"
    );
    assert!(!diagnostic.contains("Approval code"), "{diagnostic}");
    assert!(diagnostic.contains("To switch"), "{diagnostic}");
    assert!(
        diagnostic.contains("next: azami node delete"),
        "{diagnostic}"
    );
    assert!(!diagnostic.contains("--replace"), "{diagnostic}");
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
    import(&home, &bundle, origin);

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

    let runtime_directory = tempfile::tempdir_in("/tmp").unwrap();
    for language in ["en", "ja"] {
        let mut command = tokio::process::Command::from(super::azami_command(&home));
        command
            .kill_on_drop(true)
            .env("XDG_RUNTIME_DIR", runtime_directory.path())
            .args(["--lang", language]);
        if language == "en" {
            command.arg("--json");
        }
        let output = timeout(
            Duration::from_secs(8),
            command.args(["worker", "start"]).output(),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(output.status.code(), Some(12), "{output:?}");
        let stderr = String::from_utf8(output.stderr).unwrap();
        let json;
        let message = if language == "en" {
            json = serde_json::from_str::<serde_json::Value>(
                stderr.lines().last().expect("Worker failure"),
            )
            .unwrap();
            assert_eq!(json["code"], "client_authentication_failed");
            assert_eq!(json["retry_safe"], false);
            assert_eq!(
                json["next_commands"],
                serde_json::json!(["azami node add --help", "azami node delete --help"]),
            );
            json["message"].as_str().unwrap()
        } else {
            assert!(stderr.contains("client_authentication_failed"), "{stderr}");
            stderr.as_str()
        };
        let forget = message.find("azami node delete");
        let join = message.find("azami node add SERVER");
        assert!(
            forget.zip(join).is_some_and(|(forget, join)| forget < join),
            "{message}"
        );
        assert!(!message.contains("azami worker pairing"), "{message}");
        assert!(!stderr.contains(stale), "{stderr}");
    }
    assert!(store.resolve(&worker).unwrap().is_some());

    let spawn_join = |home: &std::path::Path, origin: &str, terminal: &Terminal, replace: bool| {
        let mut command = super::azami_command(home);
        command.args(["--lang", "en", "node", "add", origin]);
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
        let (output, diagnostic) = terminal.finish_capturing(child);
        (output.status, diagnostic)
    })
    .await
    .unwrap();
    assert_eq!(status.code(), Some(12), "{diagnostic}");
    assert!(
        diagnostic.contains("client_authentication_failed"),
        "{diagnostic}"
    );
    assert!(
        diagnostic.contains("next: azami node delete"),
        "{diagnostic}"
    );
    assert!(!diagnostic.contains("Approval code"), "{diagnostic}");
    assert!(store.resolve(&worker).unwrap().is_some());

    let unattended = azami(&home)
        .args(["node", "add", origin])
        .output()
        .await
        .unwrap();
    assert_eq!(unattended.status.code(), Some(12), "{unattended:?}");
    assert!(store.pending_enrollment(origin).unwrap().is_none());

    let declined_home = home.clone();
    let declined_origin = origin.clone();
    let (status, diagnostic) = tokio::task::spawn_blocking(move || {
        let mut terminal = Terminal::new();
        let mut child = spawn_join(&declined_home, &declined_origin, &terminal, false);
        let prompt = terminal.wait_output(&mut child, "Type yes to request a new registration.");
        terminal.send(b"no\n");
        let (output, diagnostic) = terminal.finish_capturing(child);
        (output.status, prompt + &diagnostic)
    })
    .await
    .unwrap();
    assert_eq!(status.code(), Some(12), "{diagnostic}");
    assert!(!diagnostic.contains("Waiting for approval"), "{diagnostic}");
    assert!(store.pending_enrollment(origin).unwrap().is_none());
    assert_eq!(
        store
            .resolve(&worker)
            .unwrap()
            .unwrap()
            .secret
            .expose_secret(),
        stale
    );

    let forgotten = success(
        azami(&home)
            .args(["node", "delete"])
            .output()
            .await
            .unwrap(),
    );
    assert_eq!(forgotten["result"]["origin"], *origin);
    assert_eq!(forgotten["result"]["next_command"], "azami node add --help");
    assert!(store.resolve(&worker).unwrap().is_none());
    assert!(store.resolve(&other).unwrap().is_some());
    assert!(store.resolve(&client_target).unwrap().is_some());
    assert!(!saved_origin.exists());

    // Recreate the rejected local state and approve its replacement in place.
    store.save_enrollment(&worker, Ok(stale.into())).unwrap();
    azami_config::save_worker_origin(&saved_origin, origin).unwrap();
    let config = azami_server::Config::load(Some(&server.config), None, None).unwrap();
    let runtime = tokio::runtime::Handle::current();
    let fresh_home = home.clone();
    let fresh_origin = origin.clone();
    let output = tokio::task::spawn_blocking(move || {
        let mut terminal = Terminal::new();
        let mut child = spawn_join(&fresh_home, &fresh_origin, &terminal, false);
        terminal.wait_output(&mut child, "Type yes to request a new registration.");
        terminal.send(b"yes\n");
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
        let store = CredentialStore::new(Some(fresh_home.join("data/azami/credentials")), FileOnly);
        let target = CredentialTarget::new(&fresh_origin, CredentialScope::Worker).unwrap();
        assert_eq!(
            store
                .resolve(&target)
                .unwrap()
                .unwrap()
                .secret
                .expose_secret(),
            stale
        );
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
        terminal.finish(child)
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
