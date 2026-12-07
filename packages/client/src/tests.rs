use super::validate_origin;

#[test]
fn accepts_verified_https_and_literal_loopback_http_origins() {
    for origin in [
        "https://example.com",
        "https://example.com:443/",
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
    routing::post,
};
use azami_protocol::azami::v1::{
    HANDSHAKE_SERVICE_HANDSHAKE_SPEC, HandshakeRequest, HandshakeResponse, PeerCompatibility,
    handshake_response::Outcome,
};
use buffa::Message;
use http::{HeaderMap, Response, StatusCode, header};
use secrecy::SecretString;
use tokio::{net::TcpListener, task::JoinHandle};

use super::{Client, ClientError, Credential};

struct TestServer {
    origin: String,
    task: JoinHandle<()>,
}

impl TestServer {
    async fn start(router: Router) -> Self {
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

    Response::builder()
        .header(header::CONTENT_TYPE, "application/proto")
        .body(Body::from(message.encode_to_vec()))
        .unwrap()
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
    let failure = client.classify_handshake_error(rejection);
    assert_eq!(failure.to_string(), "client_server_error_unknown");
    assert!(!format!("{failure:?}").contains("fixture-credential"));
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
    let failure = client.classify_handshake_error(rejection);
    assert_eq!(failure, ClientError::TlsFailed);
    assert!(!failure.retry_safe());
    assert_eq!(failure.to_string(), "client_tls_failed");
}

#[tokio::test]
async fn retries_transient_handshake_once() {
    let calls = Arc::new(AtomicUsize::default());
    let server = TestServer::start(
        Router::new()
            .route(
                HANDSHAKE_SERVICE_HANDSHAKE_SPEC.procedure,
                post(|State(calls): State<Arc<AtomicUsize>>| async move {
                    calls.fetch_add(1, Ordering::Relaxed);
                    Response::builder()
                        .status(StatusCode::SERVICE_UNAVAILABLE)
                        .body(Body::empty())
                        .unwrap()
                }),
            )
            .with_state(calls.clone()),
    )
    .await;

    assert_eq!(
        client(&server.origin).connect().await,
        Err(ClientError::Unavailable)
    );
    assert_eq!(calls.load(Ordering::Relaxed), 2);
}
