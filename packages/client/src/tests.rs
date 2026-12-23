use super::validate_origin;

#[test]
fn accepts_verified_https_and_literal_loopback_http_origins() {
    for origin in [
        "https://example.com",
        "https://example.com:443/",
        "https://例え.example",
        "http://127.0.0.1:4000",
        "http://[::1]:4000/",
    ] {
        assert!(validate_origin(origin).is_ok(), "{origin}");
    }
}

#[test]
fn rejects_origins_that_could_send_credentials_to_an_unintended_endpoint() {
    for origin in [
        "http://localhost:4000",
        "http://127.1:4000",
        "http://192.0.2.1",
        "http://[::ffff:127.0.0.1]",
        "https://test-token@example.com",
        "https://@example.com",
        "https://example.com/path",
        "https://example.com/?query=not-an-origin",
        "https://example.com/#fragment",
        "https://example.com:0",
        "https://example.com:65536",
        "https://%00.example.com",
        "https://token@例え.example",
        "https://例え.example:0",
        "/relative",
    ] {
        assert!(validate_origin(origin).is_err(), "{origin}");
    }
}

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use axum::{
    Router,
    body::{Body, Bytes},
    extract::State,
    response::IntoResponse,
    routing::post,
};
use azami_protocol::azami::v1::{
    HANDSHAKE_SERVICE_HANDSHAKE_SPEC, HandshakeRequest, HandshakeResponse, PeerCompatibility,
    handshake_response::Outcome,
};
use buffa::Message;
use connectrpc::ConnectError;
use http::{HeaderMap, Response, StatusCode, header};
use secrecy::SecretString;
use tokio::{net::TcpListener, task::JoinHandle};

use super::{Client, ClientError, Credential, UNARY_RETRY_DELAY};

#[test]
fn owned_observations_cannot_be_downgraded_to_legacy_seats() {
    use super::{
        ObservationSnapshot, ObservedPane, ObservedSession, OwnedLaunchObservation,
        OwnedLaunchProvider, WorkerObservationReport, filter_worker_observations,
    };

    let owned = ObservedPane {
        pane_id: "owned-pane".into(),
        session: ObservedSession {
            session_id: format!("owned:codex:{}", "1a".repeat(16)),
            agent_runtime_id: Some("codex".into()),
            owned_launch: OwnedLaunchObservation {
                launch_id: "1a".repeat(16),
                provider: OwnedLaunchProvider::Codex.into(),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        }
        .into(),
        ..Default::default()
    };
    let mut snapshot = WorkerObservationReport::Snapshot(Box::new(ObservationSnapshot {
        panes: vec![owned.clone()],
        ..Default::default()
    }));
    filter_worker_observations(&mut snapshot, true, true);
    assert!(
        matches!(&snapshot, WorkerObservationReport::Snapshot(snapshot)
        if snapshot.panes == [owned.clone()])
    );
    filter_worker_observations(&mut snapshot, true, false);
    assert!(
        matches!(&snapshot, WorkerObservationReport::Snapshot(snapshot)
        if snapshot.panes[0].pane_id == "owned-pane"
            && snapshot.panes[0].session.as_option().is_none())
    );
    let mut update = WorkerObservationReport::PaneUpdated(Box::new(owned));
    filter_worker_observations(&mut update, false, false);
    assert!(matches!(&update, WorkerObservationReport::PaneUpdated(pane)
        if pane.session.as_option().is_none()));
}

pub(super) struct TestServer {
    pub(super) origin: String,
    task: JoinHandle<()>,
}

impl TestServer {
    pub(super) async fn start(router: Router) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let task = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        Self { origin, task }
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn client(origin: &str) -> Client {
    Client::new(
        origin,
        5_000,
        Credential::Client(SecretString::from("fixture-credential")),
    )
    .unwrap()
}

fn handshake_response(
    minimum_supported_version: u32,
    version: u32,
    selected: u32,
) -> Response<Body> {
    let message = HandshakeResponse {
        peer: PeerCompatibility {
            minimum_supported_version,
            version,
            capabilities: vec!["unknown.test-capability".to_owned()],
            ..Default::default()
        }
        .into(),
        outcome: Some(Outcome::NegotiatedVersion(selected)),
        ..Default::default()
    };

    protobuf(&message)
}

#[tokio::test]
async fn report_without_recorded_lookup_retries_gate_but_stops_after_generic_503() {
    use azami_protocol::azami::v1::SubmitReportRequest;
    use std::{
        sync::atomic::{AtomicUsize, Ordering},
        time::Duration,
    };

    let requests = std::sync::Arc::new(AtomicUsize::new(0));
    let router = Router::new()
        .route(
            "/azami.v1.HandshakeService/Handshake",
            post(|| async { handshake_response(1, 1, 1) }),
        )
        .route(
            "/azami.v1.FormationService/SubmitReport",
            post({
                let requests = std::sync::Arc::clone(&requests);
                move || async move {
                    let message = match requests.fetch_add(1, Ordering::Relaxed) {
                        0 => azami_protocol::LEDGER_READER_UNAVAILABLE,
                        _ => "unclassified failure",
                    };
                    (
                        StatusCode::SERVICE_UNAVAILABLE,
                        [(header::CONTENT_TYPE, "application/json")],
                        connectrpc::ConnectError::unavailable(message).to_json(),
                    )
                }
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let running = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let result = Client::submit_report_with_member(
        SubmitReportRequest {
            command_id: "original-report".into(),
            ..Default::default()
        },
        Duration::from_secs(2),
        Duration::from_secs(2),
        async || {
            Client::new(
                &origin,
                2_000,
                Credential::Member(SecretString::from("fixture-member")),
            )
        },
        |error| *error,
        |error| error,
    )
    .await;
    assert!(matches!(result, Err(ClientError::OutcomeUnknown)));
    assert_eq!(requests.load(Ordering::Relaxed), 2);
    running.abort();
}

#[tokio::test]
async fn worker_subscription_distinguishes_truncation_from_peer_errors() {
    use crate::WorkerHandshake;
    use azami_protocol::{
        WORKER_CONNECTION_CAPABILITY,
        azami::v1::{WORKER_SERVICE_SUBSCRIBE_DELIVERIES_SPEC, WorkerConnection},
    };

    let cases = [
        ("", Err(ClientError::Unavailable), true),
        ("{}", Ok(None), false),
        (
            r#"{"error":{"code":"internal","message":"a server failure"}}"#,
            Err(ClientError::ServerErrorUnknown),
            false,
        ),
        (
            r#"{"error":{"code":"unauthenticated","message":"credential revoked"}}"#,
            Err(ClientError::RemoteAuthenticationRejected),
            false,
        ),
    ];
    for (terminal, expected, truncated) in cases {
        let router = Router::new()
            .route(
                HANDSHAKE_SERVICE_HANDSHAKE_SPEC.procedure,
                post(|| async {
                    protobuf(&HandshakeResponse {
                        peer: PeerCompatibility {
                            minimum_supported_version: 1,
                            version: 1,
                            capabilities: vec![WORKER_CONNECTION_CAPABILITY.into()],
                            ..Default::default()
                        }
                        .into(),
                        outcome: Some(Outcome::NegotiatedVersion(1)),
                        worker: WorkerConnection {
                            node_id: "node".into(),
                            generation: "generation".into(),
                            ..Default::default()
                        }
                        .into(),
                        ..Default::default()
                    })
                }),
            )
            .route(
                WORKER_SERVICE_SUBSCRIBE_DELIVERIES_SPEC.procedure,
                post(move || async move {
                    // Deliver one decodable message before either valid termination
                    // metadata or an HTTP EOF with no terminal envelope.
                    let mut bytes = vec![0, 0, 0, 0, 0];
                    if !truncated {
                        bytes.push(2);
                        bytes.extend_from_slice(
                            &u32::try_from(terminal.len()).unwrap().to_be_bytes(),
                        );
                        bytes.extend_from_slice(terminal.as_bytes());
                    }
                    Response::builder()
                        .header(header::CONTENT_TYPE, "application/connect+proto")
                        .body(Body::from(bytes))
                        .unwrap()
                }),
            );
        let server = TestServer::start(router).await;
        let worker = Client::new(
            &server.origin,
            5_000,
            Credential::Worker("fixture-credential".into()),
        )
        .unwrap()
        .connect_worker(WorkerHandshake::default())
        .await
        .unwrap();
        let mut subscription = worker.subscribe_deliveries().await.unwrap();
        assert!(subscription.receive().await.unwrap().is_some());
        let outcome = subscription
            .receive()
            .await
            .map(|delivery| delivery.map(|_| ()));
        assert_eq!(outcome, expected);
    }
}

#[tokio::test]
#[allow(
    deprecated,
    reason = "Use the same explicit provider as OriginTransport for the plaintext HTTP/2 fixture"
)]
async fn worker_classifies_goaway_for_an_unprocessed_stream_as_unavailable() {
    use connectrpc::client::{ClientBody, ClientTransport};
    use hyper_rustls::HttpsConnectorBuilder;
    use hyper_util::{client::legacy::Client as HyperClient, rt::TokioExecutor};
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

    use super::{OriginTransport, worker_rpc_error};

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (finished, hold_connection) = tokio::sync::oneshot::channel();
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut preface = [0; 24];
        socket.read_exact(&mut preface).await.unwrap();
        assert_eq!(&preface, b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n");
        let mut header = [0; 9];
        loop {
            socket.read_exact(&mut header).await.unwrap();
            let length = u32::from_be_bytes([0, header[0], header[1], header[2]]);
            let mut payload = vec![0; usize::try_from(length).unwrap()];
            socket.read_exact(&mut payload).await.unwrap();
            if header[3] == 1 {
                // A HEADERS frame confirms that the request was in flight.
                break;
            }
        }
        socket
            .write_all(&[0, 0, 0, 4, 0, 0, 0, 0, 0])
            .await
            .unwrap(); // SETTINGS
        socket
            .write_all(&[0, 0, 8, 7, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0])
            .await
            .unwrap(); // GOAWAY: last processed stream zero, NO_ERROR
        // Keep TCP open so a missing response is attributed to GOAWAY.
        hold_connection.await.unwrap();
    });
    let tls = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .unwrap()
    .with_root_certificates(rustls::RootCertStore::empty())
    .with_no_client_auth();
    let connector = HttpsConnectorBuilder::new()
        .with_tls_config(tls)
        .https_or_http()
        .enable_http2()
        .build();
    let mut http = HyperClient::builder(TokioExecutor::new());
    http.http2_only(true).retry_canceled_requests(false);
    let transport = OriginTransport {
        http: http.build(connector),
        body_observation: None,
    };
    let request = http::Request::post(format!(
        "http://{address}/azami.v1.WorkerService/SubscribeDeliveries"
    ))
    .body(ClientBody::default())
    .unwrap();
    let result = tokio::time::timeout(std::time::Duration::from_secs(2), transport.send(request))
        .await
        .expect("GOAWAY must reject the unprocessed stream");
    let Err(error) = result else {
        panic!("a GOAWAY without a response cannot open a subscription")
    };
    assert_eq!(worker_rpc_error(error), ClientError::Unavailable);
    finished.send(()).unwrap();
    server.await.unwrap();
}

#[tokio::test]
async fn worker_startup_treats_refused_connection_and_http_503_as_temporary() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let unavailable_origin = format!("http://{}", listener.local_addr().unwrap());
    drop(listener);

    let starting = TestServer::start(Router::new().route(
        HANDSHAKE_SERVICE_HANDSHAKE_SPEC.procedure,
        post(|| async { StatusCode::SERVICE_UNAVAILABLE }),
    ))
    .await;
    for origin in [&unavailable_origin, &starting.origin] {
        let worker = Client::new(
            origin,
            1_000,
            Credential::Worker("fixture-credential".into()),
        )
        .unwrap();
        let Err(error) = worker
            .connect_worker(super::WorkerHandshake::default())
            .await
        else {
            panic!("a Server that is not ready must not establish a Worker generation");
        };
        // On Windows the closed port can consume the entire connect budget
        // before a refusal arrives. The HTTP 503 still has to be Unavailable.
        if cfg!(windows) && origin == &unavailable_origin {
            assert!(
                matches!(
                    error,
                    ClientError::Unavailable | ClientError::DeadlineExceeded
                ),
                "{origin}: {error:?}"
            );
            assert!(error.retry_safe());
        } else {
            assert_eq!(error, ClientError::Unavailable, "{origin}");
        }
    }
}

#[tokio::test]
async fn authenticates_and_negotiates_each_logical_connection() {
    let calls = Arc::new(AtomicUsize::default());
    let router = Router::new()
        .route(
            HANDSHAKE_SERVICE_HANDSHAKE_SPEC.procedure,
            post(|State(calls): State<Arc<AtomicUsize>>, headers: HeaderMap, body: Bytes| async move {
                assert_eq!(headers[header::AUTHORIZATION], "Bearer fixture-credential");
                let request = HandshakeRequest::decode(&mut body.as_ref()).unwrap();
                let peer = request.peer.as_option().unwrap();
                assert_eq!((peer.minimum_supported_version, peer.version), (1, 1));

                if calls.fetch_add(1, Ordering::Relaxed) == 0 {
                    handshake_response(1, 2, 1)
                } else {
                    handshake_response(2, 2, 2)
                }
            }),
        )
        .with_state(calls.clone());
    let server = TestServer::start(router).await;
    let client = client(&server.origin);

    assert_eq!(client.connect().await, Ok(1));
    assert_eq!(
        client.connect().await,
        Err(ClientError::ProtocolIncompatible)
    );
    assert_eq!(calls.load(Ordering::Relaxed), 2);
}

#[tokio::test]
async fn distinguishes_incompatible_member_exchange_peers_from_rejected_worker_credentials() {
    use azami_protocol::{CODE_ENROLLMENT_CAPABILITY, MEMBER_CREDENTIAL_CAPABILITY};

    for (discovery, supports_exchange, expected) in [
        (None, false, ClientError::ProtocolIncompatible),
        (Some(false), true, ClientError::ProtocolIncompatible),
        (Some(true), false, ClientError::ProtocolIncompatible),
        (Some(true), true, ClientError::RemoteAuthenticationRejected),
    ] {
        let handshakes = Arc::new(AtomicUsize::new(0));
        let calls = Arc::clone(&handshakes);
        let router = Router::new()
            .route(
                HANDSHAKE_SERVICE_HANDSHAKE_SPEC.procedure,
                post(move |headers: HeaderMap, body: Bytes| {
                    let calls = Arc::clone(&calls);
                    async move {
                        let request = HandshakeRequest::decode(&mut body.as_ref()).unwrap();
                        assert!(request.worker.as_option().is_none());
                        let capabilities = &request.peer.as_option().unwrap().capabilities;
                        if calls.fetch_add(1, Ordering::Relaxed) == 0 {
                            assert_eq!(capabilities, &[MEMBER_CREDENTIAL_CAPABILITY]);
                            assert_eq!(headers[header::AUTHORIZATION], "Bearer fixture-worker");
                            return StatusCode::UNAUTHORIZED.into_response();
                        }
                        assert_eq!(capabilities, &[CODE_ENROLLMENT_CAPABILITY]);
                        assert!(!headers.contains_key(header::AUTHORIZATION));
                        let Some(discovery) = discovery else {
                            return StatusCode::UNAUTHORIZED.into_response();
                        };
                        let mut supported = Vec::new();
                        if discovery {
                            supported.push(CODE_ENROLLMENT_CAPABILITY.to_owned());
                        }
                        if supports_exchange {
                            supported.push(MEMBER_CREDENTIAL_CAPABILITY.to_owned());
                        }
                        protobuf(&HandshakeResponse {
                            peer: PeerCompatibility {
                                minimum_supported_version: 1,
                                version: 1,
                                capabilities: supported,
                                ..Default::default()
                            }
                            .into(),
                            outcome: Some(Outcome::NegotiatedVersion(1)),
                            ..Default::default()
                        })
                    }
                }),
            )
            .fallback(|| async { panic!("the client sent a Member credential RPC") });
        let server = TestServer::start(router).await;
        let client = Client::new(
            &server.origin,
            5_000,
            Credential::Worker(SecretString::from("fixture-worker")),
        )
        .unwrap();

        assert_eq!(
            client.member_credential_exchange().await.err(),
            Some(expected)
        );
        assert_eq!(handshakes.load(Ordering::Relaxed), 2);
    }
}

#[tokio::test]
async fn rejects_redirects_without_a_second_request() {
    let forwarded = Arc::new(AtomicUsize::default());
    let destination = TestServer::start(
        Router::new()
            .fallback(|State(forwarded): State<Arc<AtomicUsize>>| async move {
                forwarded.fetch_add(1, Ordering::Relaxed);
                StatusCode::OK
            })
            .with_state(forwarded.clone()),
    )
    .await;
    let location = destination.origin.clone();
    let server = TestServer::start(Router::new().route(
        HANDSHAKE_SERVICE_HANDSHAKE_SPEC.procedure,
        post(move || async move {
            (
                StatusCode::TEMPORARY_REDIRECT,
                [(header::LOCATION, location)],
            )
        }),
    ))
    .await;
    assert_eq!(
        client(&server.origin).connect().await,
        Err(ClientError::EndpointRejected)
    );
    assert_eq!(forwarded.load(Ordering::Relaxed), 0);
}

#[tokio::test]
async fn classifies_rejected_members_and_redacts_unknown_server_errors() {
    let member_server = TestServer::start(Router::new().route(
        HANDSHAKE_SERVICE_HANDSHAKE_SPEC.procedure,
        post(|| async { StatusCode::UNAUTHORIZED }),
    ))
    .await;
    let client = Client::new(
        &member_server.origin,
        5_000,
        Credential::Member(SecretString::from("fixture-member")),
    )
    .unwrap();
    let failure = client.connect().await.unwrap_err();
    assert_eq!(failure, ClientError::MemberCredentialRejected);
    assert!(!failure.retry_safe());

    let rejection = connectrpc::ConnectError::internal("fixture-credential");
    let failure = client.classify_rpc_error(rejection);
    assert_eq!(failure.to_string(), "client_server_error_unknown");
    assert!(!format!("{failure:?}").contains("fixture-credential"));
}

#[tokio::test]
async fn rejected_member_run_control_points_to_the_worker_without_replaying() {
    use std::sync::Mutex;

    use azami_protocol::azami::v1::{
        EndRunRequest, EndRunResponse, FORMATION_SERVICE_END_RUN_SPEC,
    };

    let requests = Arc::new(Mutex::new(Vec::new()));
    let router =
        Router::new()
            .route(
                HANDSHAKE_SERVICE_HANDSHAKE_SPEC.procedure,
                post(
                    |State(requests): State<Arc<Mutex<Vec<&'static str>>>>, headers: HeaderMap| async move {
                        let event = match headers[header::AUTHORIZATION].to_str().unwrap() {
                            "Bearer fixture-member" => "old handshake",
                            "Bearer renewed-member" => "renewed handshake",
                            other => panic!("unexpected credential {other:?}"),
                        };
                        requests.lock().unwrap().push(event);
                        handshake_response(1, 1, 1)
                    },
                ),
            )
            .route(
                FORMATION_SERVICE_END_RUN_SPEC.procedure,
                post(
                    |State(requests): State<Arc<Mutex<Vec<&'static str>>>>,
                     headers: HeaderMap,
                     body: Bytes| async move {
                        let request = EndRunRequest::decode(&mut body.as_ref()).unwrap();
                        assert_eq!(request.command_id, "fixture-command");
                        assert_eq!(request.run_id, "fixture-run");
                        match headers[header::AUTHORIZATION].to_str().unwrap() {
                            "Bearer fixture-member" => {
                                requests.lock().unwrap().push("rejected end");
                                (
                                    StatusCode::UNAUTHORIZED,
                                    [(header::CONTENT_TYPE, "application/json")],
                                    r#"{"code":"unauthenticated","message":"Member credential rejected"}"#,
                                )
                                    .into_response()
                            }
                            "Bearer renewed-member" => {
                                requests.lock().unwrap().push("renewed end");
                                (
                                    [(header::CONTENT_TYPE, "application/proto")],
                                    EndRunResponse {
                                        run_id: request.run_id,
                                        ..Default::default()
                                    }
                                    .encode_to_vec(),
                                )
                                    .into_response()
                            }
                            other => panic!("unexpected credential {other:?}"),
                        }
                    },
                ),
            )
            .fallback(|State(requests): State<Arc<Mutex<Vec<&'static str>>>>| async move {
                requests.lock().unwrap().push("unexpected RPC");
                StatusCode::NOT_FOUND
            })
            .with_state(requests.clone());
    let server = TestServer::start(router).await;
    let client = Client::new(
        &server.origin,
        5_000,
        Credential::Member(SecretString::from("fixture-member")),
    )
    .unwrap();

    let command = EndRunRequest {
        command_id: "fixture-command".into(),
        run_id: "fixture-run".into(),
        ..Default::default()
    };
    let failure = client.end_run(command.clone()).await.unwrap_err();
    assert_eq!(failure, ClientError::MemberCredentialRejected);
    assert_eq!(failure.next_action(), super::RecoveryAction::RestoreMember);
    assert!(!failure.retry_safe());
    assert_eq!(*requests.lock().unwrap(), ["old handshake", "rejected end"]);

    let recovered = Client::new(
        &server.origin,
        5_000,
        Credential::Member(SecretString::from("renewed-member")),
    )
    .unwrap();
    assert_eq!(
        recovered.end_run(command).await.unwrap().run_id,
        "fixture-run"
    );
    assert_eq!(
        *requests.lock().unwrap(),
        [
            "old handshake",
            "rejected end",
            "renewed handshake",
            "renewed end"
        ]
    );
}

#[tokio::test]
async fn rejects_a_tls_alert_without_sending_http_authorization() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("https://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut record = [0_u8; 5];
        socket.read_exact(&mut record).await.unwrap();
        assert_eq!(record[0], 0x16, "the first record must be a TLS handshake");
        let length = usize::from(u16::from_be_bytes([record[3], record[4]]));
        let mut hello = vec![0; length];
        socket.read_exact(&mut hello).await.unwrap();
        assert_eq!(
            hello.first(),
            Some(&0x01),
            "the handshake must be a ClientHello"
        );
        // Send a fatal handshake_failure alert before any HTTP data is accepted.
        socket
            .write_all(&[0x15, 0x03, 0x03, 0x00, 0x02, 0x02, 0x28])
            .await
            .unwrap();
        let mut after_alert = Vec::new();
        socket.read_to_end(&mut after_alert).await.unwrap();
        assert!(
            !after_alert
                .windows(b"Bearer fixture-credential".len())
                .any(|bytes| bytes == b"Bearer fixture-credential")
        );
        listener
    });

    let error = client(&origin).connect().await.unwrap_err();
    assert_eq!(error, ClientError::TlsFailed);
    assert!(!error.retry_safe());
    let listener = tokio::time::timeout(std::time::Duration::from_secs(5), server)
        .await
        .unwrap()
        .unwrap()
        .into_std()
        .unwrap();
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock,
        "TLS rejection must not open a fallback connection",
    );
}

#[test]
fn marks_the_authorization_header_sensitive() {
    let credential = Credential::Client(SecretString::from("fixture-credential"));
    let header = credential.bearer_header().unwrap();
    assert!(header.is_sensitive());
    assert!(!format!("{header:?}").contains("fixture-credential"));
}

#[test]
fn reports_tls_verification_failure_without_the_transport_message() {
    let client = client("https://example.com");
    let rejection = connectrpc::ConnectError::unavailable_from_transport(
        "fixture-credential",
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            rustls::Error::InvalidCertificate(rustls::CertificateError::UnknownIssuer),
        ),
    );
    let failure = client.classify_rpc_error(rejection);
    assert_eq!(failure, ClientError::TlsFailed);
    assert!(!failure.retry_safe());
    assert_eq!(failure.to_string(), "client_tls_failed");
}

#[tokio::test]
async fn retries_transient_handshake_with_the_same_credential() {
    let calls = Arc::new(AtomicUsize::default());
    let server = TestServer::start(
        Router::new()
            .route(
                HANDSHAKE_SERVICE_HANDSHAKE_SPEC.procedure,
                post(
                    |State(calls): State<Arc<AtomicUsize>>, headers: HeaderMap| async move {
                        assert_eq!(headers[header::AUTHORIZATION], "Bearer fixture-credential");
                        if calls.fetch_add(1, Ordering::Relaxed) < 2 {
                            return StatusCode::SERVICE_UNAVAILABLE.into_response();
                        }
                        handshake_response(1, 1, 1)
                    },
                ),
            )
            .with_state(calls.clone()),
    )
    .await;

    assert_eq!(client(&server.origin).connect().await, Ok(1));
    assert_eq!(calls.load(Ordering::Relaxed), 3);
}

#[tokio::test]
async fn replays_the_same_v1_run_start_with_the_remaining_budget() {
    use std::sync::Mutex;

    use azami_protocol::azami::v1::{
        FORMATION_SERVICE_START_RUN_SPEC, StartRunRequest, StartRunResponse,
    };

    #[derive(Default)]
    struct RunStartTrace {
        committed: Option<StartRunRequest>,
        requests: Vec<(&'static str, u64)>,
    }

    fn timeout_ms(headers: &HeaderMap) -> u64 {
        headers["connect-timeout-ms"]
            .to_str()
            .expect("the Connect timeout is ASCII")
            .parse()
            .expect("the Connect timeout is an integer")
    }

    let trace = Arc::new(Mutex::new(RunStartTrace::default()));
    let router = Router::new()
        .route(
            HANDSHAKE_SERVICE_HANDSHAKE_SPEC.procedure,
            post(
                |State(trace): State<Arc<Mutex<RunStartTrace>>>, headers: HeaderMap| async move {
                    trace
                        .lock()
                        .unwrap()
                        .requests
                        .push(("handshake", timeout_ms(&headers)));
                    handshake_response(1, 1, 1)
                },
            ),
        )
        .route(
            FORMATION_SERVICE_START_RUN_SPEC.procedure,
            post(
                |State(trace): State<Arc<Mutex<RunStartTrace>>>,
                 headers: HeaderMap,
                 body: Bytes| async move {
                    assert_eq!(headers[header::AUTHORIZATION], "Bearer fixture-credential");
                    let request = StartRunRequest::decode(&mut body.as_ref()).unwrap();
                    let mut trace = trace.lock().unwrap();
                    trace.requests.push(("start", timeout_ms(&headers)));
                    match &trace.committed {
                        None => {
                            trace.committed = Some(request);
                            StatusCode::SERVICE_UNAVAILABLE.into_response()
                        }
                        Some(original) => {
                            assert_eq!(&request, original);
                            protobuf(&StartRunResponse {
                                run_id: "fixture-run".to_owned(),
                                ..Default::default()
                            })
                        }
                    }
                },
            ),
        )
        .with_state(trace.clone());
    let server = TestServer::start(router).await;
    let budget_ms = 4_000;
    let client = Client::new(
        &server.origin,
        budget_ms,
        Credential::Client(SecretString::from("fixture-credential")),
    )
    .unwrap();
    let request = StartRunRequest {
        command_id: "fixture-command".to_owned(),
        formation_toml: "version = 1".to_owned(),
        source_run_id: Some("source-run".into()),
        initial_seats: vec![super::SeatAdd {
            role_id: "coordinator".into(),
            member_id: "coordinator-member".into(),
            target: super::SeatTarget {
                node_id: "node-1".into(),
                pane_id: "pane-1".into(),
                session_id: "session-1".into(),
                binding_revision: "binding-revision".into(),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        }],
        ..Default::default()
    };
    let reply = client.start_run(request.clone()).await.unwrap();

    assert_eq!(reply.run_id, "fixture-run");
    let trace = trace.lock().unwrap();
    assert_eq!(trace.committed, Some(request));
    let [
        ("handshake", first_handshake),
        ("start", first_start),
        ("handshake", second_handshake),
        ("start", second_start),
    ] = trace.requests.as_slice()
    else {
        panic!("expected one handshake per attempt: {:?}", trace.requests);
    };
    assert!(*first_handshake <= budget_ms);
    assert!(*first_start <= *first_handshake);
    // Allow one millisecond for the precision of the relative wire timeout.
    let minimum_elapsed = UNARY_RETRY_DELAY.as_millis() - 1;
    assert!(u128::from(*second_handshake) + minimum_elapsed <= u128::from(*first_start));
    assert!(0 < *second_start && *second_start <= *second_handshake);
}

#[tokio::test]
async fn run_start_keeps_the_original_outcome_unknown_after_retry_handshake_refusal() {
    use std::sync::Mutex;

    use azami_protocol::{
        ENROLLED_TEAM_CREATE_CAPABILITY,
        azami::v1::{
            FORMATION_SERVICE_READ_PICKER_VIEW_SPEC, FORMATION_SERVICE_START_RUN_SPEC,
            ReadPickerViewRequest, ReadPickerViewResponse, StartRunRequest, StartRunResponse,
            WorkerCreateSource,
        },
    };

    #[derive(Default)]
    struct Trace {
        handshakes: AtomicUsize,
        committed: Mutex<Vec<StartRunRequest>>,
        lookups: AtomicUsize,
    }
    let trace = Arc::new(Trace::default());
    let server = TestServer::start(
        Router::new()
            .route(
                HANDSHAKE_SERVICE_HANDSHAKE_SPEC.procedure,
                post(|State(trace): State<Arc<Trace>>| async move {
                    let attempt = trace.handshakes.fetch_add(1, Ordering::Relaxed);
                    let capabilities = if attempt == 1 {
                        Vec::new()
                    } else {
                        vec![ENROLLED_TEAM_CREATE_CAPABILITY.into()]
                    };
                    protobuf(&HandshakeResponse {
                        peer: PeerCompatibility {
                            minimum_supported_version: 1,
                            version: 1,
                            capabilities,
                            ..Default::default()
                        }
                        .into(),
                        outcome: Some(Outcome::NegotiatedVersion(1)),
                        ..Default::default()
                    })
                }),
            )
            .route(
                FORMATION_SERVICE_START_RUN_SPEC.procedure,
                post(|State(trace): State<Arc<Trace>>, body: Bytes| async move {
                    let request = StartRunRequest::decode(&mut body.as_ref()).unwrap();
                    trace.committed.lock().unwrap().push(request);
                    StatusCode::SERVICE_UNAVAILABLE
                }),
            )
            .route(
                FORMATION_SERVICE_READ_PICKER_VIEW_SPEC.procedure,
                post(|State(trace): State<Arc<Trace>>, body: Bytes| async move {
                    let request = ReadPickerViewRequest::decode(&mut body.as_ref()).unwrap();
                    trace.lookups.fetch_add(1, Ordering::Relaxed);
                    let committed = trace.committed.lock().unwrap();
                    let [original] = committed.as_slice() else {
                        panic!("expected one write");
                    };
                    assert_eq!(
                        request.worker_create_command_id.as_deref(),
                        Some(original.command_id.as_str())
                    );
                    assert_eq!(request.worker_create, original.worker_create);
                    protobuf(&ReadPickerViewResponse {
                        committed_worker_create: StartRunResponse {
                            run_id: super::start_run_id(&original.command_id),
                            team_name: original.team_name.clone(),
                            ..Default::default()
                        }
                        .into(),
                        ..Default::default()
                    })
                }),
            )
            .with_state(Arc::clone(&trace)),
    )
    .await;
    let client = Client::new(
        &server.origin,
        4_000,
        Credential::Worker("fixture-worker".into()),
    )
    .unwrap();
    let source = WorkerCreateSource {
        pane_id: "fixture-pane".into(),
        session_id: "fixture-session".into(),
        intent_digest: vec![0; 32],
        ..Default::default()
    };
    let request = StartRunRequest {
        command_id: "fixture-command".into(),
        team_name: "fixture-team".into(),
        worker_create: source.clone().into(),
        ..Default::default()
    };
    let error = client.start_run(request.clone()).await.unwrap_err();
    assert_eq!(error, ClientError::OutcomeUnknown);
    assert_eq!(error.next_action(), super::RecoveryAction::InspectOutcome);
    assert!(!error.retry_safe());
    assert_eq!(trace.handshakes.load(Ordering::Relaxed), 2);
    assert_eq!(trace.lookups.load(Ordering::Relaxed), 0);
    let view = client
        .read_picker_view(ReadPickerViewRequest {
            worker_create_command_id: Some(request.command_id.clone()),
            worker_create: source.into(),
            ..Default::default()
        })
        .await
        .unwrap();
    let recorded = view.committed_worker_create.as_option().unwrap();
    assert_eq!(recorded.run_id, super::start_run_id(&request.command_id));
    assert_eq!(recorded.team_name, request.team_name);
    assert_eq!(*trace.committed.lock().unwrap(), [request]);
    assert_eq!(trace.lookups.load(Ordering::Relaxed), 1);
}

#[tokio::test]
async fn preceding_picker_peer_cannot_supply_an_enrolled_read() {
    use azami_protocol::{
        ENROLLED_TEAM_CREATE_CAPABILITY,
        azami::v1::{FORMATION_SERVICE_READ_PICKER_VIEW_SPEC, WorkerCreateSource},
    };

    let server = TestServer::start(
        Router::new()
            .route(
                HANDSHAKE_SERVICE_HANDSHAKE_SPEC.procedure,
                post(|| async {
                    protobuf(&HandshakeResponse {
                        peer: PeerCompatibility {
                            minimum_supported_version: 1,
                            version: 1,
                            capabilities: vec![ENROLLED_TEAM_CREATE_CAPABILITY.into()],
                            ..Default::default()
                        }
                        .into(),
                        outcome: Some(Outcome::NegotiatedVersion(1)),
                        ..Default::default()
                    })
                }),
            )
            .route(
                FORMATION_SERVICE_READ_PICKER_VIEW_SPEC.procedure,
                post(|| async { protobuf(&super::ReadPickerViewResponse::default()) }),
            ),
    )
    .await;
    let worker = Client::new(
        &server.origin,
        4_000,
        Credential::Worker("fixture-worker".into()),
    )
    .unwrap();
    let base = super::ReadPickerViewRequest {
        worker_create: Some(WorkerCreateSource {
            pane_id: "fixture-pane".into(),
            session_id: "fixture-session".into(),
            intent_digest: vec![0; 32],
            ..Default::default()
        })
        .into(),
        ..Default::default()
    };
    assert!(worker.read_picker_view(base.clone()).await.is_ok());
    for request in [
        super::ReadPickerViewRequest {
            enrolled_current_panes: true,
            ..base.clone()
        },
        super::ReadPickerViewRequest {
            enrolled_team_directory: Some(super::ListActiveTeamsRequest::default()).into(),
            ..base.clone()
        },
        super::ReadPickerViewRequest {
            enrolled_team_status: Some(super::ReadRunStatusRequest {
                run_id: "run:fixture".into(),
                ..Default::default()
            })
            .into(),
            ..base
        },
    ] {
        assert_eq!(
            worker.read_picker_view(request).await.unwrap_err(),
            ClientError::ProtocolIncompatible
        );
    }
}

#[tokio::test]
async fn does_not_replay_a_possibly_dispatched_run_start_without_a_command_id() {
    use azami_protocol::azami::v1::{FORMATION_SERVICE_START_RUN_SPEC, StartRunRequest};

    let calls = Arc::new(AtomicUsize::default());
    let router = Router::new()
        .route(
            HANDSHAKE_SERVICE_HANDSHAKE_SPEC.procedure,
            post(|| async { handshake_response(1, 1, 1) }),
        )
        .route(
            FORMATION_SERVICE_START_RUN_SPEC.procedure,
            post(|State(calls): State<Arc<AtomicUsize>>| async move {
                calls.fetch_add(1, Ordering::Relaxed);
                StatusCode::SERVICE_UNAVAILABLE
            }),
        )
        .with_state(calls.clone());
    let server = TestServer::start(router).await;
    let failure = client(&server.origin)
        .start_run(StartRunRequest::default())
        .await
        .unwrap_err();

    assert_eq!(failure, ClientError::OutcomeUnknown);
    assert_eq!(failure.next_action(), super::RecoveryAction::InspectOutcome);
    assert!(!failure.retry_safe());
    assert_eq!(calls.load(Ordering::Relaxed), 1);
}

#[tokio::test]
async fn role_addition_stops_before_dispatch_on_an_old_server() {
    use super::{ApplySeatingPlanRequest, ReadPickerViewRequest};
    use azami_protocol::azami::v1::{
        FORMATION_SERVICE_APPLY_SEATING_PLAN_SPEC, FORMATION_SERVICE_READ_PICKER_VIEW_SPEC,
    };

    let calls = Arc::new(AtomicUsize::default());
    let unexpected = |State(calls): State<Arc<AtomicUsize>>| async move {
        calls.fetch_add(1, Ordering::Relaxed);
        StatusCode::IM_A_TEAPOT
    };
    let server = TestServer::start(
        Router::new()
            .route(
                HANDSHAKE_SERVICE_HANDSHAKE_SPEC.procedure,
                post(|| async {
                    protobuf(&HandshakeResponse {
                        peer: PeerCompatibility {
                            minimum_supported_version: 1,
                            version: 1,
                            capabilities: vec![azami_protocol::PICKER_VIEW_CAPABILITY.into()],
                            ..Default::default()
                        }
                        .into(),
                        outcome: Some(Outcome::NegotiatedVersion(1)),
                        ..Default::default()
                    })
                }),
            )
            .route(
                FORMATION_SERVICE_APPLY_SEATING_PLAN_SPEC.procedure,
                post(unexpected),
            )
            .route(
                FORMATION_SERVICE_READ_PICKER_VIEW_SPEC.procedure,
                post(unexpected),
            )
            .with_state(Arc::clone(&calls)),
    )
    .await;
    let client = client(&server.origin);
    let intent = Some(br#"[3,"member-add","team",[]]"#.to_vec());
    assert_eq!(
        client
            .read_picker_view(ReadPickerViewRequest {
                seating_intent: intent.clone(),
                ..Default::default()
            })
            .await,
        Err(ClientError::RoleAdditionUnsupported)
    );
    assert_eq!(
        client
            .apply_seating_plan(ApplySeatingPlanRequest {
                seating_intent: intent,
                ..Default::default()
            })
            .await,
        Err(ClientError::RoleAdditionUnsupported)
    );
    assert_eq!(calls.load(Ordering::Relaxed), 0);
}

#[tokio::test]
async fn sends_seating_preconditions_and_does_not_retry_a_command_conflict() {
    use azami_protocol::azami::v1::FORMATION_SERVICE_APPLY_SEATING_PLAN_SPEC;

    use super::{
        ApplySeatingPlanRequest, ApplySeatingPlanResponse, SeatAdd, SeatTarget, SeatingChange,
    };

    let request = ApplySeatingPlanRequest {
        command_id: "seat-fixture".into(),
        run_id: "run-fixture".into(),
        seating_plan_revision: "seating-revision-fixture".into(),
        changes: vec![SeatingChange {
            action: SeatAdd {
                role_id: "reviewer".into(),
                member_id: "reviewer-member".into(),
                target: SeatTarget {
                    node_id: "node-fixture".into(),
                    pane_id: "pane-fixture".into(),
                    session_id: "session-fixture".into(),
                    binding_revision: "binding-revision-fixture".into(),
                    ..Default::default()
                }
                .into(),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        }],
        ..Default::default()
    };
    let calls = Arc::new(AtomicUsize::default());
    let server = TestServer::start(
        Router::new()
            .route(
                HANDSHAKE_SERVICE_HANDSHAKE_SPEC.procedure,
                post(|| async { handshake_response(1, 1, 1) }),
            )
            .route(
                FORMATION_SERVICE_APPLY_SEATING_PLAN_SPEC.procedure,
                post({
                    let expected = request.clone();
                    let calls = Arc::clone(&calls);
                    move |headers: HeaderMap, bytes: Bytes| async move {
                        assert_eq!(headers[header::AUTHORIZATION], "Bearer fixture-credential");
                        let request = ApplySeatingPlanRequest::decode(&mut bytes.as_ref()).unwrap();
                        calls.fetch_add(1, Ordering::Relaxed);
                        if request.seating_plan_revision != expected.seating_plan_revision {
                            assert_eq!(request.command_id, expected.command_id);
                            return (
                                StatusCode::BAD_REQUEST,
                                [(header::CONTENT_TYPE, "application/json")],
                                r#"{"code":"failed_precondition","message":"ledger_command_conflict"}"#,
                            )
                                .into_response();
                        }
                        assert_eq!(request, expected);
                        protobuf(&ApplySeatingPlanResponse {
                            run_id: request.run_id,
                            ..Default::default()
                        })
                    }
                }),
            ),
    )
    .await;

    let client = client(&server.origin);
    let result = client.apply_seating_plan(request.clone()).await.unwrap();
    assert_eq!(result.run_id, "run-fixture");
    assert_eq!(calls.load(Ordering::Relaxed), 1);

    let conflict = client
        .apply_seating_plan(ApplySeatingPlanRequest {
            seating_plan_revision: "different-seating-revision".into(),
            ..request
        })
        .await
        .unwrap_err();
    assert_eq!(conflict.code(), "ledger_command_conflict");
    assert_eq!(conflict.exit_code(), 5);
    assert!(!conflict.retry_safe());
    assert_eq!(calls.load(Ordering::Relaxed), 2);
}

#[tokio::test]
async fn classifies_only_known_run_rejections_as_actionable() {
    use axum::response::Response as AxumResponse;
    use azami_protocol::azami::v1::FORMATION_SERVICE_END_RUN_SPEC;

    use super::EndRunRequest;

    let server = TestServer::start(
        Router::new()
            .route(
                HANDSHAKE_SERVICE_HANDSHAKE_SPEC.procedure,
                post(|| async { handshake_response(1, 1, 1) }),
            )
            .route(
                FORMATION_SERVICE_END_RUN_SPEC.procedure,
                post(|body: Bytes| async move {
                    let request = EndRunRequest::decode(&mut body.as_ref()).unwrap();
                    let (status, code, message) = match request.run_id.as_str() {
                        "missing" => (
                            StatusCode::NOT_FOUND,
                            "not_found",
                            "unapproved server prose",
                        ),
                        "denied" => (
                            StatusCode::FORBIDDEN,
                            "permission_denied",
                            "unapproved server prose",
                        ),
                        "invalid" => (
                            StatusCode::BAD_REQUEST,
                            "invalid_argument",
                            "unapproved server prose",
                        ),
                        "unknown" => (
                            StatusCode::BAD_REQUEST,
                            "failed_precondition",
                            "unapproved server prose",
                        ),
                        rejection => (StatusCode::BAD_REQUEST, "failed_precondition", rejection),
                    };
                    AxumResponse::builder()
                        .status(status)
                        .header(header::CONTENT_TYPE, "application/json")
                        .body(Body::from(format!(
                            "{{\"code\":\"{code}\",\"message\":\"{message}\"}}"
                        )))
                        .unwrap()
                }),
            ),
    )
    .await;
    let client = client(&server.origin);
    for (run, code, exit) in [
        ("missing", "run_not_found", 5),
        ("denied", "run_actor_required", 6),
        ("invalid", "invalid_arguments", 2),
        ("unknown", "client_server_error_unknown", 14),
    ]
    .into_iter()
    .chain(
        [
            "ledger_command_conflict",
            "ledger_event_kind_unavailable",
            "run_ended",
            "run_has_open_assignments",
            "assignment_not_found",
            "assignment_already_closed",
            "assignment_result_required",
            "seating_plan_stale",
            "seat_binding_changed",
            "target_session_ineligible",
            "role_occupant_changed",
            "seating_plan_conflict",
            "member_has_open_assignments",
            "handover_set_changed",
            "coordinator_role_required",
        ]
        .into_iter()
        .map(|code| (code, code, 5)),
    ) {
        let error = client
            .end_run(EndRunRequest {
                run_id: run.into(),
                command_id: "end-fixture".into(),
                ..Default::default()
            })
            .await
            .unwrap_err();
        assert_eq!(error.code(), code);
        assert_eq!(error.exit_code(), exit);
        assert!(!error.retry_safe());
        if code == "target_session_ineligible" {
            assert_eq!(error.next_action(), super::RecoveryAction::InspectOutcome);
        }
    }
}

#[test]
fn reserved_member_id_is_an_unsafe_to_retry_usage_error() {
    let rejection = super::RunRejection::from_rpc(&connectrpc::ConnectError::invalid_argument(
        "reserved_member_id",
    ))
    .unwrap();
    let error = ClientError::RunRejected(rejection);
    assert_eq!(error.code(), "reserved_member_id");
    assert_eq!(error.exit_code(), 2);
    assert!(!error.retry_safe());
}

#[test]
fn run_rejection_reads_recovery_from_a_known_seating_detail() {
    use super::{
        ClientError, RecoveryAction, RunRejection, SeatingIssue, SeatingIssueReason,
        SeatingRecoveryAction,
    };
    use connectrpc::{ConnectError, ErrorDetail};

    let issue = SeatingIssue {
        reason: SeatingIssueReason::IdentityPending.into(),
        recovery_action: SeatingRecoveryAction::InteractWithAgent.into(),
        ..Default::default()
    };
    let valid = ErrorDetail::from_message("azami.v1.SeatingIssue", &issue);
    let unknown = ErrorDetail::from_message(
        "azami.v1.SeatingIssue",
        &SeatingIssue {
            recovery_action: SeatingRecoveryAction::Unspecified.into(),
            ..issue
        },
    );
    let invalid = ErrorDetail {
        value: Some("!".into()),
        ..valid.clone()
    };
    let wrong_type = ErrorDetail {
        type_url: "azami.v1.OtherIssue".into(),
        ..valid.clone()
    };
    for (wire_code, detail, code, recovery) in [
        (
            "target_session_ineligible",
            valid.clone(),
            "seat_identity_pending",
            RecoveryAction::InteractWithAgent,
        ),
        (
            "target_session_ineligible",
            unknown,
            "target_session_ineligible",
            RecoveryAction::InspectOutcome,
        ),
        (
            "target_session_ineligible",
            invalid,
            "target_session_ineligible",
            RecoveryAction::InspectOutcome,
        ),
        (
            "target_session_ineligible",
            wrong_type,
            "target_session_ineligible",
            RecoveryAction::InspectOutcome,
        ),
        (
            "seat_binding_changed",
            valid,
            "seat_binding_changed",
            RecoveryAction::InspectOutcome,
        ),
    ] {
        let error = ConnectError::failed_precondition(wire_code).with_detail(detail);
        let rejection = ClientError::RunRejected(RunRejection::from_rpc(&error).unwrap());
        assert_eq!(rejection.code(), code);
        assert_eq!(rejection.exit_code(), 5);
        assert_eq!(rejection.next_action(), recovery);
        assert!(!rejection.retry_safe());
    }
}

#[tokio::test]
async fn writes_assignments_and_reports_with_the_original_member_credential() {
    use azami_protocol::azami::v1::{
        CreateAssignmentRequest, CreateAssignmentResponse,
        FORMATION_SERVICE_CREATE_ASSIGNMENT_SPEC, FORMATION_SERVICE_SUBMIT_REPORT_SPEC, ReportKind,
        SubmitReportRequest, SubmitReportResponse,
    };

    let task = CreateAssignmentRequest {
        command_id: "assign-fixture".into(),
        run_id: "run-fixture".into(),
        member_id: "assignee".into(),
        summary: "Review the change".into(),
        editable_paths: vec!["README.md".into()],
        acceptance_criteria: vec!["Verify the outcome".into()],
        ..Default::default()
    };
    let report = SubmitReportRequest {
        command_id: "report-fixture".into(),
        assignment_id: "assignment-fixture".into(),
        kind: ReportKind::Result.into(),
        body: "The outcome is verified.".into(),
        ..Default::default()
    };
    let lost_report = SubmitReportRequest {
        command_id: "lost-report-reply".into(),
        ..report.clone()
    };
    let lost_report_attempts = Arc::new(AtomicUsize::new(0));
    let router = Router::new()
        .route(
            HANDSHAKE_SERVICE_HANDSHAKE_SPEC.procedure,
            post(|headers: HeaderMap| async move {
                assert_eq!(headers[header::AUTHORIZATION], "Bearer fixture-member");
                handshake_response(1, 1, 1)
            }),
        )
        .route(
            FORMATION_SERVICE_CREATE_ASSIGNMENT_SPEC.procedure,
            post({
                let expected = task.clone();
                move |headers: HeaderMap, body: Bytes| async move {
                    assert_eq!(headers[header::AUTHORIZATION], "Bearer fixture-member");
                    assert_eq!(
                        CreateAssignmentRequest::decode(&mut body.as_ref()).unwrap(),
                        expected
                    );
                    protobuf(&CreateAssignmentResponse {
                        assignment_id: "assignment-fixture".into(),
                        ..Default::default()
                    })
                }
            }),
        )
        .route(
            FORMATION_SERVICE_SUBMIT_REPORT_SPEC.procedure,
            post({
                let expected = report.clone();
                let lost_report = lost_report.clone();
                let attempts = Arc::clone(&lost_report_attempts);
                move |headers: HeaderMap, body: Bytes| {
                    let expected = expected.clone();
                    let lost_report = lost_report.clone();
                    let attempts = Arc::clone(&attempts);
                    async move {
                        assert_eq!(headers[header::AUTHORIZATION], "Bearer fixture-member");
                        let request = SubmitReportRequest::decode(&mut body.as_ref()).unwrap();
                        if request.command_id == lost_report.command_id {
                            assert_eq!(request, lost_report);
                            if attempts.fetch_add(1, Ordering::Relaxed) < 2 {
                                // The first submission reached the peer before its reply was lost.
                                return StatusCode::SERVICE_UNAVAILABLE.into_response();
                            }
                            return protobuf(&SubmitReportResponse {
                                report_id: "recorded-before-restart".into(),
                                ..Default::default()
                            });
                        }
                        assert_eq!(request, expected);
                        protobuf(&SubmitReportResponse {
                            report_id: "report-fixture".into(),
                            ..Default::default()
                        })
                    }
                }
            }),
        );
    let server = TestServer::start(router).await;
    let client = Client::new(
        &server.origin,
        1_000,
        Credential::Member(SecretString::from("fixture-member")),
    )
    .unwrap();

    assert_eq!(
        client.create_task(task).await.unwrap().assignment_id,
        "assignment-fixture"
    );
    assert_eq!(
        client.submit_report(report).await.unwrap().report_id,
        "report-fixture"
    );
    let recovered = client.submit_report(lost_report).await.unwrap();
    assert_eq!(recovered.report_id, "recorded-before-restart");
    assert_eq!(lost_report_attempts.load(Ordering::Relaxed), 3);
}

#[tokio::test]
async fn ends_the_requested_run_with_the_operator_credential() {
    use azami_protocol::azami::v1::FORMATION_SERVICE_END_RUN_SPEC;

    use super::{EndRunRequest, EndRunResponse};

    let server = TestServer::start(
        Router::new()
            .route(
                HANDSHAKE_SERVICE_HANDSHAKE_SPEC.procedure,
                post(|headers: HeaderMap| async move {
                    assert_eq!(headers[header::AUTHORIZATION], "Bearer fixture-operator");
                    handshake_response(1, 1, 1)
                }),
            )
            .route(
                FORMATION_SERVICE_END_RUN_SPEC.procedure,
                post(|headers: HeaderMap, body: Bytes| async move {
                    assert_eq!(headers[header::AUTHORIZATION], "Bearer fixture-operator");
                    let request = EndRunRequest::decode(&mut body.as_ref()).unwrap();
                    assert_eq!(request.command_id, "end-fixture");
                    assert_eq!(request.run_id, "run-fixture");
                    protobuf(&EndRunResponse {
                        run_id: request.run_id,
                        ..Default::default()
                    })
                }),
            ),
    )
    .await;
    let client = Client::new(
        &server.origin,
        5_000,
        Credential::Client(SecretString::from("fixture-operator")),
    )
    .unwrap();

    let result = client
        .end_run(EndRunRequest {
            command_id: "end-fixture".into(),
            run_id: "run-fixture".into(),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(result.run_id, "run-fixture");
}

#[tokio::test]
async fn does_not_retry_a_conflicting_run_start() {
    use std::sync::Mutex;

    use azami_protocol::azami::v1::{
        FORMATION_SERVICE_START_RUN_SPEC, StartRunRequest, StartRunResponse,
    };

    let requests = Arc::new(Mutex::new(Vec::<StartRunRequest>::new()));
    let router = Router::new()
        .route(
            HANDSHAKE_SERVICE_HANDSHAKE_SPEC.procedure,
            post(|| async { handshake_response(1, 1, 1) }),
        )
        .route(
            FORMATION_SERVICE_START_RUN_SPEC.procedure,
            post(|State(requests): State<Arc<Mutex<Vec<StartRunRequest>>>>, body: Bytes| async move {
                let request = StartRunRequest::decode(&mut body.as_ref()).unwrap();
                let mut requests = requests.lock().unwrap();
                let response = match requests.first() {
                    None => protobuf(&StartRunResponse {
                        run_id: "fixture-run".to_owned(),
                        ..Default::default()
                    }),
                    Some(original) if request.command_id == original.command_id && &request != original => (
                        StatusCode::CONFLICT,
                        [(header::CONTENT_TYPE, "application/json")],
                        r#"{"code":"already_exists","message":"fixture-private-diagnostic"}"#,
                    )
                        .into_response(),
                    Some(_) => StatusCode::BAD_REQUEST.into_response(),
                };
                requests.push(request);
                response
            }),
        )
        .with_state(requests.clone());
    let server = TestServer::start(router).await;
    let client = client(&server.origin);
    let original = StartRunRequest {
        command_id: "fixture-command".to_owned(),
        formation_toml: "version = 1".to_owned(),
        ..Default::default()
    };
    let conflict = StartRunRequest {
        formation_toml: "version = 2".to_owned(),
        ..original.clone()
    };
    assert_eq!(
        client.start_run(original.clone()).await.unwrap().run_id,
        "fixture-run"
    );

    // The V1 transport has no typed ledger error detail. Its fallback must
    // remain non-retryable and must not forward the server's diagnostic.
    let failure = client.start_run(conflict.clone()).await.unwrap_err();
    assert_eq!(failure, ClientError::ServerErrorUnknown);
    assert!(!failure.retry_safe());
    assert_eq!(failure.to_string(), "client_server_error_unknown");
    assert_eq!(*requests.lock().unwrap(), [original, conflict]);
}

pub(super) fn protobuf(message: &impl Message) -> Response<Body> {
    Response::builder()
        .header(header::CONTENT_TYPE, "application/proto")
        .body(Body::from(message.encode_to_vec()))
        .unwrap()
}

#[test]
fn uses_the_extended_deadline_only_for_replayable_calls() {
    use std::{num::NonZeroU64, time::Duration};

    use super::ReplayPolicy;

    let client = Client::new(
        "http://127.0.0.1",
        10_000,
        Credential::Client(SecretString::from("fixture-credential")),
    )
    .unwrap()
    .with_replayable_unary_deadline(NonZeroU64::new(30_000).unwrap());
    assert_eq!(
        client.unary_budget_for(ReplayPolicy::ReadOnly),
        Duration::from_secs(30)
    );
    for has_command_id in [false, true] {
        let policy = ReplayPolicy::IdempotentCommand { has_command_id };
        let seconds = if has_command_id { 30 } else { 10 };
        assert_eq!(
            client.unary_budget_for(policy),
            Duration::from_secs(seconds)
        );
    }
    assert_eq!(
        client.unary_budget_for(ReplayPolicy::Mutation),
        Duration::from_secs(10)
    );
}

#[tokio::test(start_paused = true)]
async fn unary_retries_across_a_server_replacement_gap() {
    use std::{cell::RefCell, time::Duration};
    use tokio::time::Instant;

    let client = Client::new(
        "http://127.0.0.1",
        12_000,
        Credential::Client(SecretString::from("fixture-credential")),
    )
    .unwrap();
    let start = Instant::now();
    let attempts = RefCell::new(Vec::new());
    let gap = Duration::from_secs(10);
    let result = client
        .retry_unary(super::ReplayPolicy::ReadOnly, async |deadline| {
            assert_eq!(deadline, start + Duration::from_secs(12));
            let elapsed = Instant::now() - start;
            attempts.borrow_mut().push(elapsed);
            if elapsed < gap {
                return Err(ClientError::Unavailable);
            }
            Ok(())
        })
        .await;

    let attempts = attempts.into_inner();
    assert_eq!(result, Ok(()));
    assert!(attempts.len() < 32, "{attempts:?}");
    assert!(attempts.last().unwrap() < &Duration::from_secs(12));
}

#[tokio::test(start_paused = true)]
async fn retry_reuses_the_original_deadline() {
    use std::{cell::Cell, time::Duration};
    use tokio::time::{Instant, sleep, timeout_at};

    let client = Client::new(
        "http://127.0.0.1",
        100,
        Credential::Client(SecretString::from("fixture-credential")),
    )
    .unwrap();
    let start = Instant::now();
    let calls = Cell::new(0);
    let failure = client
        .retry_unary(
            super::ReplayPolicy::ReadOnly,
            async |deadline| -> Result<(), ClientError> {
                assert_eq!(deadline, start + Duration::from_millis(100));
                calls.set(calls.get() + 1);
                if calls.get() == 1 {
                    sleep(Duration::from_millis(50)).await;
                    return Err(ClientError::Unavailable);
                }
                timeout_at(deadline, std::future::pending())
                    .await
                    .map_err(|_| ClientError::DeadlineExceeded)
            },
        )
        .await;

    assert_eq!(failure, Err(ClientError::DeadlineExceeded));
    assert_eq!(Instant::now() - start, Duration::from_millis(100));
    assert_eq!(calls.get(), 2);
}

#[tokio::test]
async fn reads_picker_observations_and_run_seating_together() {
    use azami_protocol::{
        PICKER_VIEW_CAPABILITY,
        azami::v1::{
            FORMATION_SERVICE_READ_PICKER_VIEW_SPEC, ObservationFreshness, ObservedPane,
            ObservedSession, PickerPaneObservation, PickerSeat, PickerSeating,
        },
    };

    let router = Router::new()
        .route(
            HANDSHAKE_SERVICE_HANDSHAKE_SPEC.procedure,
            post(|headers: HeaderMap, body: Bytes| async move {
                assert_eq!(headers[header::AUTHORIZATION], "Bearer fixture-credential");
                let request = HandshakeRequest::decode_from_slice(&body).unwrap();
                assert_eq!(request.peer.capabilities, [PICKER_VIEW_CAPABILITY]);
                protobuf(&HandshakeResponse {
                    peer: PeerCompatibility {
                        version: 1,
                        minimum_supported_version: 1,
                        capabilities: vec![PICKER_VIEW_CAPABILITY.into()],
                        ..Default::default()
                    }
                    .into(),
                    outcome: Some(Outcome::NegotiatedVersion(1)),
                    ..Default::default()
                })
            }),
        )
        .route(
            FORMATION_SERVICE_READ_PICKER_VIEW_SPEC.procedure,
            post(|headers: HeaderMap, body: Bytes| async move {
                assert_eq!(headers[header::AUTHORIZATION], "Bearer fixture-credential");
                let request = super::ReadPickerViewRequest::decode_from_slice(&body).unwrap();
                let mut view = super::ReadPickerViewResponse {
                    panes: vec![
                        PickerPaneObservation {
                            node_id: "node-1".into(),
                            pane: ObservedPane {
                                pane_id: "pane-1".into(),
                                session: ObservedSession {
                                    session_id: "session-1".into(),
                                    ..Default::default()
                                }
                                .into(),
                                ..Default::default()
                            }
                            .into(),
                            freshness: ObservationFreshness::Current.into(),
                            binding_revision: Some("binding-revision".into()),
                            ..Default::default()
                        },
                        PickerPaneObservation {
                            node_id: "node-2".into(),
                            pane: ObservedPane {
                                pane_id: "pane-1".into(),
                                ..Default::default()
                            }
                            .into(),
                            freshness: ObservationFreshness::Stale.into(),
                            ..Default::default()
                        },
                    ],
                    seating: PickerSeating {
                        run_id: "run-1".into(),
                        seating_plan_revision: "seating-revision".into(),
                        role_ids: vec!["coordinator".into(), "reviewer".into()],
                        seats: vec![PickerSeat {
                            role_id: "reviewer".into(),
                            member_id: "member-1".into(),
                            node_id: "node-1".into(),
                            pane_id: "pane-1".into(),
                            session_id: "session-1".into(),
                            ..Default::default()
                        }],
                        ..Default::default()
                    }
                    .into(),
                    ..Default::default()
                };
                if request.run_id.is_none() {
                    view.seating = Default::default();
                }
                protobuf(&view)
            }),
        );
    let server = TestServer::start(router).await;
    let client = client(&server.origin);
    let view = client
        .read_picker_view(super::ReadPickerViewRequest {
            run_id: Some("run-1".into()),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(
        view.panes[0].binding_revision.as_deref(),
        Some("binding-revision")
    );
    assert_eq!(view.panes[0].pane.session.session_id, "session-1");
    assert_eq!(view.panes[1].freshness, ObservationFreshness::Stale);
    assert_eq!(view.panes[1].binding_revision, None);
    assert_eq!(view.seating.seating_plan_revision, "seating-revision");
    assert_eq!(view.seating.role_ids, ["coordinator", "reviewer"]);
    assert_eq!(view.seating.seats[0].member_id, "member-1");
    let initial = client
        .read_picker_view(super::ReadPickerViewRequest::default())
        .await
        .unwrap();
    assert_eq!(initial.panes, view.panes);
    assert!(initial.seating.is_unset());
    assert_eq!(
        client
            .read_picker_view(super::ReadPickerViewRequest {
                run_id: Some("wrong-run".into()),
                ..Default::default()
            })
            .await,
        Err(ClientError::ProtocolIncompatible)
    );
}

#[tokio::test]
async fn refuses_picker_reads_when_the_server_lacks_the_capability() {
    use azami_protocol::azami::v1::FORMATION_SERVICE_READ_PICKER_VIEW_SPEC;

    let router = Router::new()
        .route(
            HANDSHAKE_SERVICE_HANDSHAKE_SPEC.procedure,
            post(|| async { handshake_response(1, 1, 1) }),
        )
        .route(
            FORMATION_SERVICE_READ_PICKER_VIEW_SPEC.procedure,
            post(|| async { StatusCode::IM_A_TEAPOT }),
        );
    let server = TestServer::start(router).await;
    assert_eq!(
        client(&server.origin)
            .read_picker_view(super::ReadPickerViewRequest::default())
            .await,
        Err(ClientError::ProtocolIncompatible)
    );
}

mod latency;

#[tokio::test]
async fn retries_an_inbox_read_with_the_same_member_and_cursor() {
    use azami_protocol::azami::v1::{
        FORMATION_SERVICE_READ_INBOX_SPEC, InboxEntry, ReadInboxRequest, ReadInboxResponse,
    };

    let calls = Arc::new(AtomicUsize::new(0));
    let router = Router::new()
        .route(
            HANDSHAKE_SERVICE_HANDSHAKE_SPEC.procedure,
            post(|| async { handshake_response(1, 1, 1) }),
        )
        .route(
            FORMATION_SERVICE_READ_INBOX_SPEC.procedure,
            post(
                |State(calls): State<Arc<AtomicUsize>>, headers: HeaderMap, body: Bytes| async move {
                    assert_eq!(headers[header::AUTHORIZATION], "Bearer fixture-member");
                    let message = ReadInboxRequest::decode(&mut body.as_ref()).unwrap();
                    assert_eq!((message.run_id.as_str(), message.member_id.as_str(), message.after_sequence), ("run", "member", 7));
                    if calls.fetch_add(1, Ordering::Relaxed) == 0 {
                        StatusCode::SERVICE_UNAVAILABLE.into_response()
                    } else {
                        protobuf(&ReadInboxResponse {
                            entries: vec![InboxEntry {
                                sequence: 8,
                                assignment_id: "task".into(),
                                command_id: Some("original-command".into()),
                                ..InboxEntry::default()
                            }],
                            ..ReadInboxResponse::default()
                        })
                    }
                },
            ),
        )
        .with_state(Arc::clone(&calls));
    let server = TestServer::start(router).await;
    let client = Client::new(
        &server.origin,
        5_000,
        Credential::Member(SecretString::from("fixture-member")),
    )
    .unwrap();
    let response = client
        .read_inbox(ReadInboxRequest {
            run_id: "run".into(),
            member_id: "member".into(),
            after_sequence: 7,
            ..ReadInboxRequest::default()
        })
        .await
        .unwrap();
    assert_eq!(calls.load(Ordering::Relaxed), 2);
    assert_eq!(
        response.entries[0].command_id.as_deref(),
        Some("original-command")
    );
}

#[tokio::test]
async fn classifies_run_preconditions_on_all_formation_reads() {
    use azami_protocol::azami::v1::{
        FORMATION_SERVICE_LIST_ASSIGNMENT_REPORTS_SPEC, FORMATION_SERVICE_READ_INBOX_SPEC,
        FORMATION_SERVICE_READ_RUN_STATUS_SPEC,
    };

    use super::{ListAssignmentReportsRequest, ReadInboxRequest, ReadRunStatusRequest};

    let mut router = Router::new().route(
        HANDSHAKE_SERVICE_HANDSHAKE_SPEC.procedure,
        post(|| async {
            protobuf(&HandshakeResponse {
                peer: PeerCompatibility {
                    minimum_supported_version: 1,
                    version: 1,
                    capabilities: vec![azami_protocol::RUN_MEMBER_STATUS_CAPABILITY.into()],
                    ..Default::default()
                }
                .into(),
                outcome: Some(Outcome::NegotiatedVersion(1)),
                ..Default::default()
            })
        }),
    );
    for path in [
        FORMATION_SERVICE_READ_RUN_STATUS_SPEC.procedure,
        FORMATION_SERVICE_READ_INBOX_SPEC.procedure,
        FORMATION_SERVICE_LIST_ASSIGNMENT_REPORTS_SPEC.procedure,
    ] {
        router = router.route(
            path,
            post(|| async {
                (
                    StatusCode::BAD_REQUEST,
                    [(header::CONTENT_TYPE, "application/json")],
                    r#"{"code":"failed_precondition","message":"run_ended"}"#,
                )
            }),
        );
    }
    let server = TestServer::start(router).await;
    let client = client(&server.origin);
    let errors = [
        client
            .read_run_status(ReadRunStatusRequest::default())
            .await
            .unwrap_err(),
        client
            .read_inbox(ReadInboxRequest::default())
            .await
            .unwrap_err(),
        client
            .list_task_reports(ListAssignmentReportsRequest::default())
            .await
            .unwrap_err(),
    ];
    for error in errors {
        assert_eq!(error.code(), "run_ended");
        assert_eq!(error.exit_code(), 5);
        assert!(!error.retry_safe());
    }
}

#[tokio::test]
async fn authentication_provenance_distinguishes_local_validation_from_remote_rejection() {
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let server = TestServer::start(Router::new().route(
        HANDSHAKE_SERVICE_HANDSHAKE_SPEC.procedure,
        post(move || {
            let count = count.clone();
            async move {
                count.fetch_add(1, Ordering::Relaxed);
                StatusCode::UNAUTHORIZED
            }
        }),
    ))
    .await;
    for (credential, expected, expected_calls) in [
        ("private@fixture", ClientError::AuthenticationFailed, 0),
        (
            "fixture-valid-format",
            ClientError::RemoteAuthenticationRejected,
            1,
        ),
    ] {
        let client = Client::new(
            &server.origin,
            5_000,
            Credential::Client(SecretString::from(credential)),
        )
        .unwrap();
        let error = client.connect().await.unwrap_err();
        assert_eq!(error, expected);
        assert_eq!(error.code(), "client_authentication_failed");
        assert_eq!(error.exit_code(), 12);
        assert!(!error.retry_safe());
        assert!(!format!("{error:?}").contains(credential));
        assert_eq!(calls.load(Ordering::Relaxed), expected_calls);
    }
}

#[tokio::test]
async fn discovery_rejects_old_peers_without_sending_the_read() {
    let server = TestServer::start(
        Router::new()
            .route(
                HANDSHAKE_SERVICE_HANDSHAKE_SPEC.procedure,
                post(|| async { handshake_response(1, 1, 1) }),
            )
            .fallback(|| async { panic!("unsupported discovery RPC sent") }),
    )
    .await;
    let worker = Client::new(
        &server.origin,
        1_000,
        Credential::Worker(SecretString::from("fixture-worker")),
    )
    .unwrap();
    assert_eq!(
        worker
            .discover_member_seats(super::DiscoverMemberSeatsRequest {
                pane_id: "pane".into(),
                session_id: "session".into(),
                ..Default::default()
            })
            .await
            .unwrap_err(),
        ClientError::ProtocolIncompatible
    );
}

#[tokio::test]
async fn discovery_reads_complete_results_and_rejects_missing_revision() {
    use super::{DiscoverMemberSeatsRequest, DiscoverMemberSeatsResponse, DiscoveredMemberSeat};
    for valid in [true, false] {
        let router = Router::new()
            .route(
                HANDSHAKE_SERVICE_HANDSHAKE_SPEC.procedure,
                post(|| async {
                    protobuf(&HandshakeResponse {
                        peer: PeerCompatibility {
                            version: 1,
                            minimum_supported_version: 1,
                            capabilities: vec![azami_protocol::MEMBER_IDENTITY_CAPABILITY.into()],
                            ..Default::default()
                        }
                        .into(),
                        outcome: Some(Outcome::NegotiatedVersion(1)),
                        ..Default::default()
                    })
                }),
            )
            .route(
                "/azami.v1.WorkerService/DiscoverMemberSeats",
                post(move |body: Bytes| async move {
                    let request = DiscoverMemberSeatsRequest::decode_from_slice(&body).unwrap();
                    assert_eq!(request.pane_id, "pane");
                    assert_eq!(request.session_id, "session");
                    protobuf(&DiscoverMemberSeatsResponse {
                        seats: Vec::from_fn(3, |index| DiscoveredMemberSeat {
                            run_id: format!("run-{index}"),
                            member_id: "member".into(),
                            role: "lead".into(),
                            ..Default::default()
                        }),
                        connection_generation: "generation".into(),
                        binding_revision: if valid {
                            "revision".into()
                        } else {
                            String::new()
                        },
                        ..Default::default()
                    })
                }),
            );
        let server = TestServer::start(router).await;
        let worker = Client::new(
            &server.origin,
            1_000,
            Credential::Worker(SecretString::from("fixture-worker")),
        )
        .unwrap();
        let result = worker
            .discover_member_seats(DiscoverMemberSeatsRequest {
                pane_id: "pane".into(),
                session_id: "session".into(),
                ..Default::default()
            })
            .await;
        if valid {
            assert_eq!(result.unwrap().seats.len(), 3);
        } else {
            assert_eq!(result.unwrap_err(), ClientError::ProtocolIncompatible);
        }
    }
}

#[tokio::test]
async fn report_reader_negotiates_once_and_preserves_read_rejections() {
    use azami_protocol::azami::v1::{
        FORMATION_SERVICE_LIST_ASSIGNMENT_REPORTS_SPEC, ListAssignmentReportsRequest,
        ListAssignmentReportsResponse,
    };
    let handshakes = Arc::new(AtomicUsize::new(0));
    let reads = Arc::new(AtomicUsize::new(0));
    let handshake_calls = Arc::clone(&handshakes);
    let read_calls = Arc::clone(&reads);
    let router = Router::new()
        .route(
            HANDSHAKE_SERVICE_HANDSHAKE_SPEC.procedure,
            post(move || {
                handshake_calls.fetch_add(1, Ordering::Relaxed);
                async { handshake_response(1, 1, 1) }
            }),
        )
        .route(
            FORMATION_SERVICE_LIST_ASSIGNMENT_REPORTS_SPEC.procedure,
            post(move |headers: HeaderMap| {
                let call = read_calls.fetch_add(1, Ordering::Relaxed);
                async move {
                    assert_eq!(headers[header::AUTHORIZATION], "Bearer fixture-member");
                    if call < 3 {
                        Response::builder()
                            .header(header::CONTENT_TYPE, "application/proto")
                            .body(Body::from(
                                ListAssignmentReportsResponse::default().encode_to_vec(),
                            ))
                            .unwrap()
                    } else {
                        (
                            StatusCode::BAD_REQUEST,
                            [(header::CONTENT_TYPE, "application/json")],
                            r#"{"code":"failed_precondition","message":"run_ended"}"#,
                        )
                            .into_response()
                    }
                }
            }),
        );
    let server = TestServer::start(router).await;
    let reader = Client::new(
        &server.origin,
        5_000,
        Credential::Member(SecretString::from("fixture-member")),
    )
    .unwrap()
    .into_report_reader()
    .await
    .unwrap();
    for _ in 0..3 {
        reader
            .read(ListAssignmentReportsRequest::default())
            .await
            .unwrap();
    }
    let error = reader
        .read(ListAssignmentReportsRequest::default())
        .await
        .unwrap_err();
    assert_eq!(error.code(), "run_ended");
    assert_eq!(handshakes.load(Ordering::Relaxed), 1);
    assert_eq!(reads.load(Ordering::Relaxed), 4);
}

#[tokio::test]
async fn team_directory_is_capability_gated_without_actor_fallback() {
    use azami_protocol::{
        ACTIVE_TEAM_DIRECTORY_CAPABILITY, azami::v1::FORMATION_SERVICE_LIST_ACTIVE_TEAMS_SPEC,
    };
    for supported in [false, true] {
        let router = Router::new()
            .route(
                HANDSHAKE_SERVICE_HANDSHAKE_SPEC.procedure,
                post(move |headers: HeaderMap, body: Bytes| async move {
                    assert_eq!(headers[header::AUTHORIZATION], "Bearer fixture-credential");
                    let request = HandshakeRequest::decode_from_slice(&body).unwrap();
                    assert_eq!(
                        request.peer.capabilities,
                        [ACTIVE_TEAM_DIRECTORY_CAPABILITY]
                    );
                    protobuf(&HandshakeResponse {
                        peer: PeerCompatibility {
                            version: 1,
                            minimum_supported_version: 1,
                            capabilities: if supported {
                                vec![ACTIVE_TEAM_DIRECTORY_CAPABILITY.into()]
                            } else {
                                vec![]
                            },
                            ..Default::default()
                        }
                        .into(),
                        outcome: Some(Outcome::NegotiatedVersion(1)),
                        ..Default::default()
                    })
                }),
            )
            .route(
                FORMATION_SERVICE_LIST_ACTIVE_TEAMS_SPEC.procedure,
                post(move |headers: HeaderMap, body: Bytes| async move {
                    assert!(supported, "an old server must not receive an inventory RPC");
                    assert_eq!(headers[header::AUTHORIZATION], "Bearer fixture-credential");
                    let request = super::ListActiveTeamsRequest::decode_from_slice(&body).unwrap();
                    assert_eq!(request.machine_id.as_deref(), Some("node"));
                    assert_eq!(request.page_size, 10);
                    assert_eq!(request.page_token, "opaque-cursor");
                    protobuf(&super::ListActiveTeamsResponse {
                        teams: vec![super::ActiveTeam {
                            team_id: "team".into(),
                            coordinator_node_id: Some("node".into()),
                            ..Default::default()
                        }],
                        ..Default::default()
                    })
                }),
            );
        let server = TestServer::start(router).await;
        let result = Client::new(
            &server.origin,
            5_000,
            Credential::Member(SecretString::from("fixture-credential")),
        )
        .unwrap()
        .list_active_teams(super::ListActiveTeamsRequest {
            machine_id: Some("node".into()),
            page_size: 10,
            page_token: "opaque-cursor".into(),
            ..Default::default()
        })
        .await;
        if supported {
            assert_eq!(result.unwrap().teams[0].team_id, "team");
        } else {
            assert_eq!(result, Err(ClientError::ProtocolIncompatible));
            assert_eq!(
                ClientError::ProtocolIncompatible.code(),
                "client_protocol_incompatible"
            );
        }
    }
}

#[test]
fn member_verification_accepts_only_known_status_and_reason_pairs() {
    use super::{MemberBindingFailure as Stage, member_verification_rpc_error};
    use azami_protocol::{
        MEMBER_OBSERVATION_CHANGED, MEMBER_OBSERVATION_UNAVAILABLE, MEMBER_PREPARATION_EXPIRED,
    };
    use connectrpc::ConnectError;
    for (error, expected) in [
        (
            ConnectError::permission_denied("Member binding is no longer current"),
            ClientError::MemberCredentialRejected,
        ),
        (
            ConnectError::permission_denied("private-session-or-unknown-reason"),
            ClientError::MemberCredentialRejected,
        ),
        (
            ConnectError::unauthenticated(MEMBER_PREPARATION_EXPIRED),
            ClientError::RemoteAuthenticationRejected,
        ),
        (
            ConnectError::permission_denied(MEMBER_PREPARATION_EXPIRED),
            ClientError::MemberBinding(Stage::PreparationExpired),
        ),
        (
            ConnectError::permission_denied(MEMBER_OBSERVATION_CHANGED),
            ClientError::MemberBinding(Stage::BindingChanged),
        ),
        (
            ConnectError::permission_denied(MEMBER_OBSERVATION_UNAVAILABLE),
            ClientError::MemberBinding(Stage::ObservationMissing),
        ),
        (
            ConnectError::unavailable(MEMBER_OBSERVATION_UNAVAILABLE),
            ClientError::MemberBinding(Stage::ObservationUnavailable(None)),
        ),
    ] {
        let error = member_verification_rpc_error(error);
        assert_eq!(error, expected);
        assert!(!error.to_string().contains("private-session"));
    }
}

#[test]
fn worker_retirement_distinguishes_refusals_from_a_server_interruption() {
    use super::{WorkerRetirementRefusal as Refusal, retirement_rpc_error, worker_rpc_error};
    for reason in [
        Refusal::Unsupported,
        Refusal::Stale,
        Refusal::PendingEvidence,
    ] {
        let failure = retirement_rpc_error(ConnectError::failed_precondition(reason.code()));
        assert_eq!(failure, ClientError::WorkerRetirement(reason));
        assert!(!failure.retry_safe());
        assert_eq!(failure.code(), reason.code());
    }
    for convert in [retirement_rpc_error, worker_rpc_error] {
        assert_eq!(
            convert(ConnectError::unavailable("Server is draining")),
            ClientError::Unavailable
        );
        let fenced = convert(ConnectError::failed_precondition(
            "worker_delivery_connection_expired",
        ));
        assert_eq!(fenced.code(), "worker_delivery_connection_expired");
        assert!(!fenced.retry_safe());
    }
    assert_eq!(
        retirement_rpc_error(ConnectError::failed_precondition("unexpected refusal")),
        ClientError::ServerErrorUnknown
    );
    assert_eq!(
        retirement_rpc_error(ConnectError::unavailable(
            azami_protocol::LEDGER_READER_UNAVAILABLE
        )),
        ClientError::LedgerReaderUnavailable
    );
    assert_eq!(
        retirement_rpc_error(ConnectError::failed_precondition(
            azami_protocol::LEDGER_READER_UNAVAILABLE
        )),
        ClientError::ServerErrorUnknown
    );
}

#[test]
fn team_reads_classify_only_known_ledger_diagnostics() {
    let client = client("http://127.0.0.1:1");
    for (error, code, exit) in [
        (ConnectError::internal("ledger_read"), "ledger_read", 14),
        (
            ConnectError::internal("ledger_history_unreadable"),
            "ledger_history_unreadable",
            14,
        ),
        (
            ConnectError::unavailable(azami_protocol::LEDGER_READER_UNAVAILABLE),
            "client_ledger_reader_unavailable",
            8,
        ),
        (
            ConnectError::internal(azami_protocol::LEDGER_READER_UNAVAILABLE),
            "client_server_error_unknown",
            14,
        ),
        (
            ConnectError::unauthenticated("ledger_read"),
            "client_authentication_failed",
            12,
        ),
    ] {
        let failure = client.classify_run_rpc_error(error);
        assert_eq!(failure.code(), code);
        assert_eq!(failure.exit_code(), exit);
        assert_eq!(
            failure.retry_safe(),
            code == "client_ledger_reader_unavailable"
        );
    }
}
