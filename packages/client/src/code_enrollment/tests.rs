use axum::{Router, body::Bytes, routing::post};
use azami_protocol::azami::v1::{
    CODE_ENROLLMENT_SERVICE_COMPLETE_SPEC, CODE_ENROLLMENT_SERVICE_DECIDE_SPEC,
    CODE_ENROLLMENT_SERVICE_PREVIEW_SPEC, CODE_ENROLLMENT_SERVICE_START_SPEC,
    ENROLLMENT_SERVICE_ENROLL_SPEC, HANDSHAKE_SERVICE_HANDSHAKE_SPEC, HandshakeResponse,
    PreviewCodeEnrollmentResponse, StartCodeEnrollmentResponse, StartedCodeEnrollment,
    handshake_response,
};
use buffa::Message;
use http::HeaderMap;
use secrecy::ExposeSecret;

use super::*;
use crate::tests::{TestServer, protobuf};

const ORIGIN: &str = "https://approval.example:8443";

fn client(server: &TestServer) -> CodeEnrollmentClient {
    // Transport fixture only. Public construction enforces HTTPS.
    CodeEnrollmentClient {
        origin: ORIGIN.into(),
        config: ClientConfig::new(server.origin.parse().unwrap()),
        transport: OriginTransport::new(None).unwrap(),
        budget: Duration::from_secs(5),
        worker_inspection_required: false,
    }
}

fn handshake(advertised: &'static str) -> Router {
    Router::new().route(
        HANDSHAKE_SERVICE_HANDSHAKE_SPEC.procedure,
        post(move |headers: HeaderMap, body: Bytes| async move {
            assert!(!headers.contains_key(AUTHORIZATION));
            let req = HandshakeRequest::decode_from_slice(&body).unwrap();
            assert_eq!(
                req.peer.capabilities,
                [ENROLLMENT_CAPABILITY, CODE_ENROLLMENT_CAPABILITY],
            );
            assert!(req.worker.as_option().is_none());
            protobuf(&HandshakeResponse {
                peer: PeerCompatibility {
                    version: 1,
                    minimum_supported_version: 1,
                    capabilities: vec![advertised.into()],
                    ..Default::default()
                }
                .into(),
                outcome: Some(handshake_response::Outcome::NegotiatedVersion(1)),
                ..Default::default()
            })
        }),
    )
}

#[test]
fn validates_and_canonicalizes_https_before_any_proofs_can_be_sent() {
    assert!(matches!(
        CodeEnrollmentClient::new("http://127.0.0.1:8443", 1000),
        Err(CodeEnrollmentError::Connection(
            ClientError::EndpointRejected
        ))
    ));
    assert!(matches!(
        CodeEnrollmentClient::new("https://approval.example:8443/elsewhere", 1000),
        Err(CodeEnrollmentError::Connection(
            ClientError::EndpointRejected
        ))
    ));
    let client = CodeEnrollmentClient::new("https://APPROVAL.example:8443/", 1000).unwrap();
    assert_eq!(client.origin(), ORIGIN);
}

#[tokio::test]
async fn legacy_capability_does_not_authorize_short_code_or_legacy_redemption() {
    async fn unexpected() -> &'static str {
        panic!("capability refusal must stop before any enrollment RPC")
    }
    let router = handshake(ENROLLMENT_CAPABILITY)
        .route(
            CODE_ENROLLMENT_SERVICE_START_SPEC.procedure,
            post(unexpected),
        )
        .route(ENROLLMENT_SERVICE_ENROLL_SPEC.procedure, post(unexpected));
    let server = TestServer::start(router).await;
    let failure = client(&server)
        .start(StartCodeEnrollmentRequest::default(), None)
        .await
        .unwrap_err();
    assert_eq!(failure, CodeEnrollmentError::Unsupported);
    assert!(!failure.retry_safe());
}

#[tokio::test]
async fn worker_enrollment_requires_inspection_before_dispatch() {
    async fn unexpected() -> &'static str {
        panic!("missing Worker inspection must stop before enrollment RPCs")
    }
    let router = handshake(CODE_ENROLLMENT_CAPABILITY)
        .route(
            CODE_ENROLLMENT_SERVICE_START_SPEC.procedure,
            post(unexpected),
        )
        .route(
            CODE_ENROLLMENT_SERVICE_COMPLETE_SPEC.procedure,
            post(unexpected),
        )
        .route(
            azami_protocol::azami::v1::CODE_ENROLLMENT_SERVICE_RESUME_SPEC.procedure,
            post(unexpected),
        );
    let server = TestServer::start(router).await;
    let client = client(&server).with_worker_inspection();
    let expected = CodeEnrollmentError::Connection(ClientError::ProtocolIncompatible);
    assert_eq!(client.check_capabilities().await.unwrap_err(), expected);
    assert_eq!(
        client
            .start(StartCodeEnrollmentRequest::default(), None)
            .await
            .unwrap_err(),
        expected
    );
    assert_eq!(
        client
            .resume(CodeEnrollmentProofRequest::default())
            .await
            .unwrap_err(),
        expected
    );
    assert_eq!(
        client
            .complete(CompleteCodeEnrollmentRequest::default())
            .await
            .unwrap_err(),
        expected
    );
}

#[tokio::test]
async fn short_code_roles_keep_operator_and_candidate_proofs_on_their_own_calls() {
    let pending = CodeEnrollmentAttempt {
        attempt_id: "attempt".into(),
        origin: ORIGIN.into(),
        state: State::Pending.into(),
        effects: vec![
            CodeEnrollmentEffect {
                scope: EnrollmentScope::Client.into(),
                ..Default::default()
            },
            CodeEnrollmentEffect {
                scope: EnrollmentScope::Worker.into(),
                node_id: Some("node:example".into()),
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    let router = handshake(CODE_ENROLLMENT_CAPABILITY)
        .route(
            CODE_ENROLLMENT_SERVICE_START_SPEC.procedure,
            post({
                let attempt = pending.clone();
                move |headers: HeaderMap, body: Bytes| {
                    let attempt = attempt.clone();
                    async move {
                        assert!(!headers.contains_key(AUTHORIZATION));
                        let req = StartCodeEnrollmentRequest::decode_from_slice(&body).unwrap();
                        assert_eq!(req.start_id, "start");
                        assert_eq!(req.requester_proof, [1; 32]);
                        assert_eq!(req.candidates.len(), 2);
                        assert_eq!(req.candidates[0].bearer_digest, [2; 32]);
                        assert_eq!(req.candidates[1].bearer_digest, [3; 32]);
                        protobuf(&StartCodeEnrollmentResponse {
                            outcome: StartedCodeEnrollment {
                                attempt: attempt.into(),
                                code: Some("CODE-FIXTURE".into()),
                                verification_phrase: Some("phrase fixture".into()),
                                ..Default::default()
                            }
                            .into(),
                            ..Default::default()
                        })
                    }
                }
            }),
        )
        .route(
            CODE_ENROLLMENT_SERVICE_PREVIEW_SPEC.procedure,
            post({
                let attempt = pending.clone();
                move |headers: HeaderMap, body: Bytes| {
                    let attempt = attempt.clone();
                    async move {
                        assert_eq!(headers[AUTHORIZATION], "Bearer operator-fixture");
                        let req = PreviewCodeEnrollmentRequest::decode_from_slice(&body).unwrap();
                        assert_eq!(req.code, "CODE-FIXTURE");
                        protobuf(&PreviewCodeEnrollmentResponse {
                            outcome: CodeEnrollmentPreview {
                                approval_handle: "handle".into(),
                                attempt: attempt.into(),
                                ..Default::default()
                            }
                            .into(),
                            ..Default::default()
                        })
                    }
                }
            }),
        )
        .route(
            CODE_ENROLLMENT_SERVICE_DECIDE_SPEC.procedure,
            post({
                let attempt = pending.clone();
                move |headers: HeaderMap, body: Bytes| {
                    let attempt = attempt.clone();
                    async move {
                        assert_eq!(headers[AUTHORIZATION], "Bearer operator-fixture");
                        let req = DecideCodeEnrollmentRequest::decode_from_slice(&body).unwrap();
                        assert_eq!(req.approval_handle, "handle");
                        assert_eq!(req.decision, Decision::Approve);
                        assert_eq!(req.verification_phrase.as_deref(), Some("phrase fixture"));
                        protobuf(&CodeEnrollmentResponse {
                            outcome: CodeEnrollmentAttempt {
                                state: State::Approved.into(),
                                ..attempt
                            }
                            .into(),
                            ..Default::default()
                        })
                    }
                }
            }),
        )
        .route(
            CODE_ENROLLMENT_SERVICE_COMPLETE_SPEC.procedure,
            post(|headers: HeaderMap, body: Bytes| async move {
                assert!(!headers.contains_key(AUTHORIZATION));
                let req = CompleteCodeEnrollmentRequest::decode_from_slice(&body).unwrap();
                assert_eq!(req.proof.requester_proof, [1; 32]);
                assert_eq!(
                    req.proof.attempt,
                    Some(AttemptLookup::AttemptId("attempt".into()))
                );
                let scopes: Vec<_> = req
                    .candidates
                    .iter()
                    .map(|candidate| candidate.scope)
                    .collect();
                assert_eq!(scopes, [EnrollmentScope::Client, EnrollmentScope::Worker]);
                assert_eq!(req.candidates[0].bearer, b"client-fixture");
                assert_eq!(req.candidates[1].bearer, b"worker-fixture");
                protobuf(&CodeEnrollmentResponse {
                    outcome: CodeEnrollmentRejection {
                        code: Refusal::SlowDown.into(),
                        retry_after_ms: Some(5_000),
                        ..Default::default()
                    }
                    .into(),
                    ..Default::default()
                })
            }),
        );
    let server = TestServer::start(router).await;
    let client = client(&server);
    let started = client
        .start(
            StartCodeEnrollmentRequest {
                start_id: "start".into(),
                requester_proof: vec![1; 32],
                candidates: [(EnrollmentScope::Client, 2), (EnrollmentScope::Worker, 3)]
                    .map(|(scope, value)| CodeEnrollmentCandidate {
                        scope: scope.into(),
                        bearer_digest: vec![value; 32],
                        ..Default::default()
                    })
                    .into(),
                ..Default::default()
            },
            None,
        )
        .await
        .unwrap();
    assert_eq!(started.attempt, pending);
    assert_eq!(
        started.code.as_ref().unwrap().expose_secret(),
        "CODE-FIXTURE"
    );
    assert_eq!(
        started
            .verification_phrase
            .as_ref()
            .unwrap()
            .expose_secret(),
        "phrase fixture"
    );
    let debug = format!("{started:?}");
    assert!(!debug.contains("CODE-FIXTURE"));
    assert!(!debug.contains("phrase fixture"));

    let preview = client
        .preview(
            &SecretString::from("operator-fixture"),
            PreviewCodeEnrollmentRequest {
                code: "CODE-FIXTURE".into(),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(preview.approval_handle, "handle");
    assert_eq!(preview.attempt.as_option(), Some(&pending));

    let approved = client
        .decide(
            &SecretString::from("operator-fixture"),
            DecideCodeEnrollmentRequest {
                approval_handle: preview.approval_handle,
                decision: Decision::Approve.into(),
                verification_phrase: Some("phrase fixture".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(approved.state, State::Approved);

    let refusal = client
        .complete(CompleteCodeEnrollmentRequest {
            proof: CodeEnrollmentProofRequest {
                attempt: Some(AttemptLookup::AttemptId("attempt".into())),
                requester_proof: vec![1; 32],
                ..Default::default()
            }
            .into(),
            candidates: [
                (EnrollmentScope::Client, b"client-fixture"),
                (EnrollmentScope::Worker, b"worker-fixture"),
            ]
            .map(|(scope, bearer)| CodeEnrollmentBearerProof {
                scope: scope.into(),
                bearer: bearer.to_vec(),
                ..Default::default()
            })
            .into(),
            ..Default::default()
        })
        .await
        .unwrap_err();
    assert_eq!(refusal.code(), "code_enrollment_slow_down");
    assert_eq!(refusal.retry_after_ms(), Some(5_000));
    assert!(refusal.retry_safe());
}

#[test]
fn unrecognized_refusals_do_not_become_legacy_capability_absence() {
    let unknown = CodeEnrollmentRejection {
        code: 999.into(),
        ..Default::default()
    };
    assert_eq!(
        refusal(&unknown),
        CodeEnrollmentError::Connection(ClientError::ProtocolIncompatible)
    );
    assert_eq!(
        rpc_error(ConnectError::unimplemented("unknown method"), true),
        CodeEnrollmentError::Connection(ClientError::ProtocolIncompatible)
    );
}

#[test]
fn enrollment_commit_unknown_uses_the_existing_outcome_recovery() {
    let error = rpc_error(ConnectError::unavailable("write outcome unknown"), true);
    assert_eq!(
        error,
        CodeEnrollmentError::Connection(ClientError::OutcomeUnknown)
    );
    assert_eq!(error.next_action(), RecoveryAction::InspectOutcome);
    assert_eq!(
        refusal(&CodeEnrollmentRejection {
            code: Refusal::RegistryUnavailable.into(),
            ..Default::default()
        }),
        CodeEnrollmentError::Refused {
            reason: Refusal::RegistryUnavailable,
            retry_after_ms: None,
        }
    );
}

#[tokio::test]
async fn missing_or_unknown_write_outcomes_require_reconciliation() {
    for attempt in [
        None,
        Some(CodeEnrollmentAttempt {
            attempt_id: "attempt".into(),
            origin: ORIGIN.into(),
            state: 123.into(),
            ..Default::default()
        }),
    ] {
        let start_reply = StartCodeEnrollmentResponse {
            outcome: attempt.clone().map(|attempt| {
                StartedCodeEnrollment {
                    attempt: attempt.into(),
                    ..Default::default()
                }
                .into()
            }),
            ..Default::default()
        };
        let reply = CodeEnrollmentResponse {
            outcome: attempt.map(Into::into),
            ..Default::default()
        };
        let decide_reply = reply.clone();
        let router = handshake(CODE_ENROLLMENT_CAPABILITY)
            .route(
                CODE_ENROLLMENT_SERVICE_START_SPEC.procedure,
                post(move || async move { protobuf(&start_reply) }),
            )
            .route(
                CODE_ENROLLMENT_SERVICE_DECIDE_SPEC.procedure,
                post(move || async move { protobuf(&decide_reply) }),
            )
            .route(
                CODE_ENROLLMENT_SERVICE_COMPLETE_SPEC.procedure,
                post(move || async move { protobuf(&reply) }),
            );
        let server = TestServer::start(router).await;
        let client = client(&server);
        let operator = SecretString::from("operator-fixture");
        let errors = [
            client
                .start(StartCodeEnrollmentRequest::default(), None)
                .await
                .unwrap_err(),
            client
                .decide(&operator, DecideCodeEnrollmentRequest::default())
                .await
                .unwrap_err(),
            client
                .complete(CompleteCodeEnrollmentRequest::default())
                .await
                .unwrap_err(),
        ];
        for error in errors {
            assert_eq!(
                error,
                CodeEnrollmentError::Connection(ClientError::OutcomeUnknown)
            );
            assert_eq!(error.next_action(), RecoveryAction::InspectOutcome);
        }
    }
}
