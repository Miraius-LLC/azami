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
    CaCertificates,
    code_enrollment::{
        AttemptLookup, CodeEnrollmentBearerProof, CodeEnrollmentCandidate, CodeEnrollmentClient,
        CodeEnrollmentProofRequest, CompleteCodeEnrollmentRequest, DecideCodeEnrollmentRequest,
        Decision, EnrollmentScope, State,
    },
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
    if approve {
        child.env("AZAMI_TOKEN", OPERATOR);
    }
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

#[tokio::test]
async fn an_operator_enrolled_over_private_tls_can_read_teams_with_the_normal_cli() {
    let scratch = tempfile::tempdir().unwrap();
    let home = scratch.path().join("operator");
    fs::create_dir(&home).unwrap();
    let ca = FixtureCa::new();
    let server = Server::start(&scratch.path().join("server"), &ca, false).await;
    let origin = &server.origin;
    let bundle = serde_json::json!({"result":{"origin":origin,"ca_pem":ca.pem}});
    import(&home, &bundle, origin).await;

    let client = CodeEnrollmentClient::new(origin, 4_000)
        .unwrap()
        .with_private_ca(CaCertificates::from_pem(ca.pem.as_bytes()).unwrap())
        .unwrap();
    let operator = OPERATOR.into();
    let candidate = "fixture-enrolled-operator-bearer";
    let requester_proof = vec![41; 32];
    let started = client
        .start(
            StartCodeEnrollmentRequest {
                start_id: "registered-operator-team-list".to_owned(),
                requester_proof: requester_proof.clone(),
                candidates: vec![CodeEnrollmentCandidate {
                    scope: EnrollmentScope::Client.into(),
                    bearer_digest: Sha256::digest(candidate).to_vec(),
                    ..Default::default()
                }],
                ..Default::default()
            },
            None,
        )
        .await
        .unwrap();
    let preview = client
        .preview(
            &operator,
            PreviewCodeEnrollmentRequest {
                code: started.code.unwrap().expose_secret().to_owned(),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    client
        .decide(
            &operator,
            DecideCodeEnrollmentRequest {
                approval_handle: preview.approval_handle,
                decision: Decision::Approve.into(),
                verification_phrase: Some(
                    started
                        .verification_phrase
                        .unwrap()
                        .expose_secret()
                        .to_owned(),
                ),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let active = client
        .complete(CompleteCodeEnrollmentRequest {
            proof: CodeEnrollmentProofRequest {
                attempt: Some(AttemptLookup::AttemptId(started.attempt.attempt_id)),
                requester_proof,
                ..Default::default()
            }
            .into(),
            candidates: vec![CodeEnrollmentBearerProof {
                scope: EnrollmentScope::Client.into(),
                bearer: candidate.as_bytes().to_vec(),
                ..Default::default()
            }],
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(active.state.as_known(), Some(State::Active));

    let read = success(
        azami(&home)
            .env("AZAMI_SERVER_URL", origin)
            .env("AZAMI_TOKEN", candidate)
            .args(["team", "list", "--operator"])
            .output()
            .await
            .unwrap(),
    );
    assert_eq!(read["result"]["teams"], serde_json::json!([]));
}
