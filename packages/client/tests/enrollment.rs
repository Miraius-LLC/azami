use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use axum::{
    Router,
    body::{Body, Bytes},
    response::IntoResponse,
    routing::post,
};
use azami_client::{
    ClientError, RecoveryAction,
    enrollment::{EnrollmentError, Scope, enroll},
};
use azami_protocol::{
    ENROLLMENT_CAPABILITY, ENROLLMENT_CREDENTIAL_HEADER, WORKER_CONNECTION_CAPABILITY,
    azami::v1::{
        ENROLLMENT_SERVICE_ENROLL_SPEC, EnrollRequest, EnrollResponse, Enrollment,
        EnrollmentRejection, EnrollmentScope, HANDSHAKE_SERVICE_HANDSHAKE_SPEC, HandshakeRequest,
        HandshakeResponse, PeerCompatibility, enroll_response, enrollment_rejection,
        handshake_response,
    },
};
use buffa::Message;
use http::{HeaderMap, Response, StatusCode, header};
use secrecy::{ExposeSecret, SecretString};
use tokio::{net::TcpListener, task::JoinHandle};

fn protobuf(message: &impl Message) -> Response<Body> {
    Response::builder()
        .header(header::CONTENT_TYPE, "application/proto")
        .body(Body::from(message.encode_to_vec()))
        .unwrap()
}

struct TestServer {
    origin: String,
    enroll_calls: Arc<AtomicUsize>,
    task: JoinHandle<()>,
}

impl TestServer {
    async fn start(
        requested: EnrollmentScope,
        outcome: Option<enroll_response::Outcome>,
        credential: Option<&'static str>,
    ) -> Self {
        let enroll_calls = Arc::new(AtomicUsize::new(0));
        let server_calls = Arc::clone(&enroll_calls);
        let handshakes = Arc::new(AtomicUsize::new(0));
        let completed_handshakes = Arc::clone(&handshakes);
        let router = Router::new()
            .route(
                HANDSHAKE_SERVICE_HANDSHAKE_SPEC.procedure,
                post(move |headers: HeaderMap, body: Bytes| async move {
                    assert_eq!(headers[header::AUTHORIZATION], "Bearer fixture-pairing");
                    let request = HandshakeRequest::decode(&mut body.as_ref()).unwrap();
                    let peer = request.peer.as_option().unwrap();
                    assert!(
                        peer.capabilities
                            .iter()
                            .any(|item| item == ENROLLMENT_CAPABILITY)
                    );
                    handshakes.fetch_add(1, Ordering::SeqCst);
                    protobuf(&HandshakeResponse {
                        peer: PeerCompatibility {
                            minimum_supported_version: 1,
                            version: 1,
                            capabilities: vec![
                                ENROLLMENT_CAPABILITY.to_owned(),
                                WORKER_CONNECTION_CAPABILITY.to_owned(),
                            ],
                            ..Default::default()
                        }
                        .into(),
                        outcome: Some(handshake_response::Outcome::NegotiatedVersion(1)),
                        ..Default::default()
                    })
                }),
            )
            .route(
                ENROLLMENT_SERVICE_ENROLL_SPEC.procedure,
                post(move |headers: HeaderMap, body: Bytes| async move {
                    server_calls.fetch_add(1, Ordering::SeqCst);
                    assert_eq!(completed_handshakes.load(Ordering::SeqCst), 1);
                    assert_eq!(headers[header::AUTHORIZATION], "Bearer fixture-pairing");
                    let request = EnrollRequest::decode(&mut body.as_ref()).unwrap();
                    assert_eq!(request.scope.as_known(), Some(requested));
                    let Some(outcome) = outcome else {
                        return StatusCode::SERVICE_UNAVAILABLE.into_response();
                    };
                    let mut response = protobuf(&EnrollResponse {
                        outcome: Some(outcome),
                        ..Default::default()
                    });
                    if let Some(value) = credential {
                        response.headers_mut().insert(
                            ENROLLMENT_CREDENTIAL_HEADER,
                            http::HeaderValue::from_static(value),
                        );
                    }
                    response
                }),
            );
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let task = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        Self {
            origin,
            enroll_calls,
            task,
        }
    }

    fn assert_exchange_count(&self, expected: usize) {
        assert_eq!(self.enroll_calls.load(Ordering::SeqCst), expected);
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn accepted(scope: EnrollmentScope, node_id: Option<&str>) -> enroll_response::Outcome {
    enroll_response::Outcome::Enrolled(Box::new(Enrollment {
        scope: scope.into(),
        node_id: node_id.map(str::to_owned),
        ..Default::default()
    }))
}

#[tokio::test]
async fn returns_the_server_confirmed_client_or_worker_credential() {
    for (scope, wire_scope, node_id) in [
        (Scope::Client, EnrollmentScope::Client, None),
        (Scope::Worker, EnrollmentScope::Worker, Some("fixture-node")),
    ] {
        let server = TestServer::start(
            wire_scope,
            Some(accepted(wire_scope, node_id)),
            Some("fixture-issued"),
        )
        .await;
        let result = enroll(
            &server.origin,
            5_000,
            scope,
            SecretString::from("fixture-pairing"),
        )
        .await
        .unwrap();

        assert_eq!(result.origin, format!("{}/", server.origin));
        assert_eq!(result.scope, scope);
        assert_eq!(result.node_id.as_deref(), node_id);
        assert_eq!(result.secret.expose_secret(), "fixture-issued");
        assert!(!format!("{result:?}").contains("fixture-issued"));
        server.assert_exchange_count(1);
    }
}

#[tokio::test]
async fn reports_pairing_rejections_without_retry_or_credential() {
    use enrollment_rejection::Code;

    for (code, expected) in [
        (Code::PairingInvalid, EnrollmentError::PairingInvalid),
        (Code::PairingExpired, EnrollmentError::PairingExpired),
        (Code::PairingRevoked, EnrollmentError::PairingRevoked),
        (Code::ScopeMismatch, EnrollmentError::ScopeMismatch),
    ] {
        let outcome = enroll_response::Outcome::Rejection(Box::new(EnrollmentRejection {
            code: code.into(),
            ..Default::default()
        }));
        let server = TestServer::start(EnrollmentScope::Client, Some(outcome), None).await;
        let error = enroll(
            &server.origin,
            5_000,
            Scope::Client,
            SecretString::from("fixture-pairing"),
        )
        .await
        .unwrap_err();

        assert_eq!(error, expected);
        assert!(!error.retry_safe());
        assert_eq!(
            error.exit_code(),
            ClientError::AuthenticationFailed.exit_code()
        );
        assert_eq!(error.next_action(), RecoveryAction::RestoreEnrollment);
        assert!(!error.to_string().contains("fixture-pairing"));
        server.assert_exchange_count(1);
    }
}

#[tokio::test]
async fn rejects_success_responses_without_a_usable_scoped_credential() {
    for (outcome, secret) in [
        (accepted(EnrollmentScope::Client, None), None),
        (
            accepted(EnrollmentScope::Client, None),
            Some("not a bearer"),
        ),
        (
            accepted(EnrollmentScope::Worker, Some("fixture-node")),
            Some("fixture-issued"),
        ),
    ] {
        let server = TestServer::start(EnrollmentScope::Client, Some(outcome), secret).await;
        let error = enroll(
            &server.origin,
            5_000,
            Scope::Client,
            SecretString::from("fixture-pairing"),
        )
        .await
        .unwrap_err();

        assert_eq!(
            error,
            EnrollmentError::Connection(ClientError::ProtocolIncompatible)
        );
        server.assert_exchange_count(1);
    }
}

#[tokio::test]
async fn does_not_replay_enrollment_after_an_uncertain_response() {
    let server = TestServer::start(EnrollmentScope::Client, None, None).await;
    let error = enroll(
        &server.origin,
        5_000,
        Scope::Client,
        SecretString::from("fixture-pairing"),
    )
    .await
    .unwrap_err();

    assert_eq!(
        error,
        EnrollmentError::Connection(ClientError::OutcomeUnknown)
    );
    assert!(!error.retry_safe());
    assert_eq!(error.next_action(), RecoveryAction::InspectOutcome);
    server.assert_exchange_count(1);
}
