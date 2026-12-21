use std::time::Duration;

use azami_config::ServerCredentialLifetimes;
use azami_protocol::{
    CODE_ENROLLMENT_CAPABILITY, ENROLLMENT_CAPABILITY,
    azami::v1::{
        HandshakeRequest, HandshakeResponse, PeerCompatibility, code_enrollment_response,
        preview_code_enrollment_response, start_code_enrollment_response,
    },
};
use azami_storage::{MigrationMode, Storage};
use connectrpc::codec::{decode_proto, encode_proto};
use tokio::net::TcpListener;

use super::*;

async fn serve(listener: TcpListener, router: Router) -> (String, tokio::task::JoinHandle<()>) {
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        axum::serve(
            listener,
            router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap();
    });
    (origin, server)
}

#[tokio::test]
async fn enrollment_routes_only_advertise_on_tls_and_separate_operator_authority() {
    let dir = tempfile::tempdir().unwrap();
    let url = format!(
        "sqlite://{}?mode=rwc",
        dir.path().join("ledger.db").display()
    );
    let storage = Arc::new(
        Storage::open_ledger(&url, MigrationMode::Explicit)
            .await
            .unwrap(),
    );
    let operator = "operator-fixture";
    let candidate = "client-candidate-fixture-long-value";
    let key = [42; 32];
    let authority = digest(operator);
    storage
        .configure_enrollment_registry(Some(&authority), None, None, Some(&key), false)
        .await
        .unwrap();
    let tls_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let transport = Arc::new(
        WorkerTransport::new(
            Arc::clone(&storage),
            Duration::from_secs(30),
            ServerCredentialLifetimes::resolve(None, None).unwrap(),
            crate::config::TokenHashes {
                client: Some(authority),
                worker: None,
            },
        )
        .with_code_enrollment(Some(key), false)
        .with_local_enrollment_authority(Some(&crate::config::EnrollmentAdmin {
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            runtime_directory: dir.path().join("run"),
            origin: format!("https://{}", tls_listener.local_addr().unwrap()),
            bootstrap: authority,
        })),
    );
    // The router uses the listener's known TLS state to form the canonical
    // request origin. Test the router using an in-process HTTP listener.
    let (tls_origin, tls) = serve(
        tls_listener,
        Arc::clone(&transport)
            .router(true)
            .layer(axum::Extension(Arc::clone(&transport))),
    )
    .await;
    let (plain_origin, plain) = serve(
        TcpListener::bind("127.0.0.1:0").await.unwrap(),
        Arc::clone(&transport).router(false),
    )
    .await;
    let http = reqwest::Client::builder().no_proxy().build().unwrap();
    let rpc = |origin: &str, path: &str| {
        http.post(format!("{origin}/azami.v1.{path}"))
            .header("content-type", "application/proto")
            .header("connect-protocol-version", "1")
    };

    let handshake_body = encode_proto(&HandshakeRequest {
        peer: PeerCompatibility {
            version: 1,
            minimum_supported_version: 1,
            capabilities: vec![
                ENROLLMENT_CAPABILITY.into(),
                CODE_ENROLLMENT_CAPABILITY.into(),
            ],
            ..Default::default()
        }
        .into(),
        ..Default::default()
    })
    .unwrap();
    for (origin, expected) in [(&tls_origin, true), (&plain_origin, false)] {
        let reply = rpc(origin, "HandshakeService/Handshake")
            .body(handshake_body.clone())
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .bytes()
            .await
            .unwrap();
        let reply: HandshakeResponse = decode_proto(&reply).unwrap();
        assert!(
            reply
                .peer
                .capabilities
                .iter()
                .any(|cap| cap == ENROLLMENT_CAPABILITY)
        );
        assert_eq!(
            reply
                .peer
                .capabilities
                .iter()
                .any(|cap| cap == CODE_ENROLLMENT_CAPABILITY),
            expected
        );
    }

    let request = StartCodeEnrollmentRequest {
        start_id: "test-start".into(),
        requester_proof: vec![7; 32],
        candidates: vec![azami_protocol::azami::v1::CodeEnrollmentCandidate {
            scope: EnrollmentScope::Client.into(),
            bearer_digest: digest(candidate).to_vec(),
            ..Default::default()
        }],
        ..Default::default()
    };
    let reply = rpc(&tls_origin, "CodeEnrollmentService/Start")
        .body(encode_proto(&request).unwrap())
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .bytes()
        .await
        .unwrap();
    let reply: StartCodeEnrollmentResponse = decode_proto(&reply).unwrap();
    let Some(start_code_enrollment_response::Outcome::Started(started)) = reply.outcome else {
        panic!("expected a pending code attempt");
    };
    let code = started.code.unwrap();
    let approval = rpc(&tls_origin, "CodeEnrollmentService/Preview")
        .bearer_auth(operator)
        .body(
            encode_proto(&PreviewCodeEnrollmentRequest {
                code: code.clone(),
                ..Default::default()
            })
            .unwrap(),
        )
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .bytes()
        .await
        .unwrap();
    let denied: PreviewCodeEnrollmentResponse = decode_proto(&approval).unwrap();
    assert!(matches!(
        denied.outcome,
        Some(preview_code_enrollment_response::Outcome::Rejection(rejection))
            if rejection.code == code_enrollment_rejection::Code::AuthorityRejected
    ));
    let origin = tls_origin.replacen("http://", "https://", 1);
    let local = |request| {
        storage.code_enrollment(
            registry::Registry {
                origin: &origin,
                source: "local",
                code_key: &key,
                legacy_client: None,
            },
            request,
        )
    };
    let Ok(Reply::Preview(preview)) = local(Operation::Preview {
        authority,
        code: &code,
    })
    .await
    .unwrap() else {
        panic!("expected local approval preview");
    };
    let phrase = started.verification_phrase.as_deref().unwrap();
    assert!(preview.label.as_deref() != Some(phrase));
    let decision = storage
        .code_enrollment(
            registry::Registry {
                origin: &origin,
                source: "local",
                code_key: &key,
                legacy_client: None,
            },
            Operation::Decide {
                authority,
                handle: &preview.handle,
                decision: registry::Decision::Approve(phrase),
            },
        )
        .await
        .unwrap();
    assert!(
        matches!(decision, Ok(Reply::Attempt(attempt)) if attempt.state == registry::State::Approved)
    );

    let complete_body = encode_proto(&CompleteCodeEnrollmentRequest {
        proof: CodeEnrollmentProofRequest {
            attempt: Some(code_enrollment_proof_request::Attempt::AttemptId(
                started.attempt.attempt_id.clone(),
            )),
            requester_proof: vec![7; 32],
            ..Default::default()
        }
        .into(),
        candidates: vec![azami_protocol::azami::v1::CodeEnrollmentBearerProof {
            scope: EnrollmentScope::Client.into(),
            bearer: candidate.as_bytes().to_vec(),
            ..Default::default()
        }],
        ..Default::default()
    })
    .unwrap();
    storage.lose_next_prepared_commit_acknowledgement();
    let unknown = rpc(&tls_origin, "CodeEnrollmentService/Complete")
        .body(complete_body.clone())
        .send()
        .await
        .unwrap();
    assert_eq!(unknown.status(), reqwest::StatusCode::SERVICE_UNAVAILABLE);

    let complete_reply = rpc(&tls_origin, "CodeEnrollmentService/Complete")
        .body(complete_body)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .bytes()
        .await
        .unwrap();
    let complete_reply: CodeEnrollmentResponse = decode_proto(&complete_reply).unwrap();
    assert!(
        matches!(complete_reply.outcome, Some(code_enrollment_response::Outcome::Attempt(attempt))
        if attempt.state == code_enrollment_attempt::State::Active
            && attempt.effects == started.attempt.effects)
    );

    let accepted = rpc(&tls_origin, "HandshakeService/Handshake")
        .bearer_auth(candidate)
        .body(
            encode_proto(&HandshakeRequest {
                peer: PeerCompatibility {
                    version: 1,
                    minimum_supported_version: 1,
                    ..Default::default()
                }
                .into(),
                ..Default::default()
            })
            .unwrap(),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(accepted.status(), reqwest::StatusCode::OK);
    let forbidden = http
        .post(format!("{tls_origin}/worker/pairing"))
        .bearer_auth(candidate)
        .send()
        .await
        .unwrap();
    assert_eq!(forbidden.status(), reqwest::StatusCode::FORBIDDEN);
    let denied = rpc(&tls_origin, "CodeEnrollmentService/Preview")
        .bearer_auth(candidate)
        .body(
            encode_proto(&PreviewCodeEnrollmentRequest {
                code,
                ..Default::default()
            })
            .unwrap(),
        )
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .bytes()
        .await
        .unwrap();
    let denied: PreviewCodeEnrollmentResponse = decode_proto(&denied).unwrap();
    assert!(
        matches!(denied.outcome, Some(preview_code_enrollment_response::Outcome::Rejection(rejection))
        if rejection.code == code_enrollment_rejection::Code::LookupRejected)
    );
    let revoke_context = Arc::new(WorkerTransport {
        enrollment_origin: Some(origin.clone()),
        local_enrollment_authority: Some(authority),
        ..WorkerTransport::new(
            Arc::clone(&storage),
            Duration::from_secs(30),
            ServerCredentialLifetimes::resolve(None, None).unwrap(),
            crate::config::TokenHashes {
                client: Some(authority),
                worker: None,
            },
        )
    });
    let foreign_origin = "https://foreign.example";
    let foreign = "node:foreign";
    let local_node = "node:local";
    let generation = "fixture-generation";
    for (node, node_origin, pairing, worker) in [
        (foreign, foreign_origin, [43; 32], [44; 32]),
        (local_node, origin.as_str(), [45; 32], [46; 32]),
    ] {
        assert!(
            storage
                .create_worker_pairing(node, node_origin, &pairing, Duration::from_secs(60))
                .await
                .unwrap()
        );
        assert_eq!(
            storage
                .redeem_worker_pairing(node_origin, &pairing, &worker)
                .await
                .unwrap(),
            azami_storage::WorkerPairingOutcome::Enrolled(node.into())
        );
        revoke_context.connections.connect_generation(
            node,
            generation,
            Some(worker),
            Default::default(),
            vec![],
        );
    }
    let invoke = |node: &str, bearer: &str| {
        let mut headers = axum::http::HeaderMap::new();
        headers.insert(
            axum::http::header::AUTHORIZATION,
            format!("Bearer {bearer}").parse().unwrap(),
        );
        super::super::revoke_worker(
            axum::extract::State(Arc::clone(&revoke_context)),
            axum::Extension(RequestOrigin(origin.clone())),
            headers,
            axum::extract::Path(node.to_owned()),
        )
    };
    for (node, bearer) in [(local_node, operator), (foreign, candidate)] {
        assert_eq!(
            invoke(node, bearer).await.unwrap_err().code,
            connectrpc::ErrorCode::PermissionDenied,
        );
    }
    assert_eq!(
        storage
            .authenticate_worker(foreign_origin, &[44; 32])
            .await
            .unwrap()
            .as_deref(),
        Some(foreign)
    );
    revoke_context
        .connections
        .renew(foreign, generation)
        .unwrap();
    for _ in 0..2 {
        assert_eq!(
            invoke(local_node, candidate).await.unwrap(),
            axum::http::StatusCode::NO_CONTENT
        );
    }
    assert!(
        revoke_context
            .connections
            .renew(local_node, generation)
            .is_err()
    );
    // Exercise the public boundary even with the conflicting state that
    // startup now refuses.
    let conflicting = Arc::new(WorkerTransport {
        enrollment_origin: Some(origin.clone()),
        ..WorkerTransport::new(
            Arc::clone(&storage),
            Duration::from_secs(30),
            ServerCredentialLifetimes::resolve(None, None).unwrap(),
            crate::config::TokenHashes {
                client: Some(digest(candidate)),
                worker: None,
            },
        )
    });
    let id = started.attempt.effects[0].credential_id.clone().unwrap();
    let mut bearer = axum::http::HeaderMap::new();
    bearer.insert(
        axum::http::header::AUTHORIZATION,
        format!("Bearer {candidate}").parse().unwrap(),
    );
    assert!(
        revoke_client(
            State(conflicting),
            Path(id.clone()),
            axum::Extension(RequestOrigin(origin.clone())),
            bearer,
        )
        .await
        .is_err()
    );
    assert_eq!(
        storage.enrolled_client_status(&origin, &id).await.unwrap(),
        registry::ClientStatus::Active
    );
    tls.abort();
    plain.abort();
}

#[tokio::test]
async fn interrupted_replacement_retires_only_the_predecessor() {
    check_replacement(false).await;
}

#[tokio::test]
async fn resume_retires_the_predecessor_after_lost_commit_acknowledgement() {
    check_replacement(true).await;
}

async fn check_replacement(lose_commit_ack: bool) {
    use futures_util::StreamExt as _;
    use registry::{Decision, Start};
    use tokio::time::{sleep, timeout};

    let dir = tempfile::tempdir().unwrap();
    let url = format!(
        "sqlite://{}?mode=rwc",
        dir.path().join("ledger.db").display()
    );
    let storage = Arc::new(
        Storage::open_ledger(&url, MigrationMode::Explicit)
            .await
            .unwrap(),
    );
    let authority = [31; 32];
    let old = [32; 32];
    let key = [33; 32];
    let candidate = "replacement-worker-fixture-bearer";
    let node = "node:replacement-fixture";
    let transport = Arc::new(
        WorkerTransport::new(
            Arc::clone(&storage),
            Duration::from_secs(30),
            ServerCredentialLifetimes::resolve(None, None).unwrap(),
            crate::config::TokenHashes {
                client: Some(authority),
                worker: None,
            },
        )
        .with_code_enrollment(Some(key), false),
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (http_origin, server) = serve(listener, Arc::clone(&transport).router(true)).await;
    let origin = http_origin.replacen("http://", "https://", 1);
    let context = || CodeContext {
        origin: origin.clone(),
        source: "127.0.0.1".into(),
        key,
        legacy_client: Some(authority),
    };
    storage
        .configure_enrollment_registry(Some(&authority), None, None, Some(&key), false)
        .await
        .unwrap();
    assert!(
        storage
            .create_worker_pairing(node, &origin, &[34; 32], Duration::from_secs(60))
            .await
            .unwrap()
    );
    assert_eq!(
        storage
            .redeem_worker_pairing(&origin, &[34; 32], &old)
            .await
            .unwrap(),
        azami_storage::WorkerPairingOutcome::Enrolled(node.into())
    );
    let Reply::Started(started) = context()
        .execute(
            &storage,
            Operation::Start(Start {
                id: "replace",
                candidates: vec![(Scope::Worker, digest(candidate))],
                requester: [35; 32],
                label: None,
                replacement: Some(node.into()),
                current_worker: Some(old),
            }),
        )
        .await
        .unwrap()
        .unwrap()
    else {
        panic!("expected a replacement attempt");
    };
    let Reply::Preview(preview) = context()
        .execute(
            &storage,
            Operation::Preview {
                authority,
                code: started.code.as_deref().unwrap(),
            },
        )
        .await
        .unwrap()
        .unwrap()
    else {
        panic!("expected an approval preview");
    };
    context()
        .execute(
            &storage,
            Operation::Decide {
                authority,
                handle: &preview.handle,
                decision: Decision::Approve(started.phrase.as_deref().unwrap()),
            },
        )
        .await
        .unwrap()
        .unwrap();

    let request = CompleteCodeEnrollmentRequest {
        proof: CodeEnrollmentProofRequest {
            attempt: Some(code_enrollment_proof_request::Attempt::AttemptId(
                started.attempt.id.clone(),
            )),
            requester_proof: vec![35; 32],
            ..Default::default()
        }
        .into(),
        candidates: vec![azami_protocol::azami::v1::CodeEnrollmentBearerProof {
            scope: EnrollmentScope::Worker.into(),
            bearer: candidate.as_bytes().to_vec(),
            ..Default::default()
        }],
        ..Default::default()
    };
    let connect = |generation, credential| {
        transport.connections.connect_generation(
            node,
            generation,
            Some(credential),
            Default::default(),
            Vec::new(),
        )
    };
    connect("old", old);
    let mut subscription = transport.connections.subscribe(node, "old").unwrap();

    let http = reqwest::Client::builder().no_proxy().build().unwrap();
    let resume = || async {
        let response = http
            .post(format!(
                "{http_origin}/azami.v1.CodeEnrollmentService/Resume"
            ))
            .header("content-type", "application/proto")
            .header("connect-protocol-version", "1")
            .body(encode_proto(request.proof.as_option().unwrap()).unwrap())
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .bytes()
            .await
            .unwrap();
        let response: CodeEnrollmentResponse = decode_proto(&response).unwrap();
        let Some(code_enrollment_response::Outcome::Attempt(attempt)) = response.outcome else {
            panic!("expected Resume to return the committed attempt");
        };
        assert_eq!(attempt.attempt_id, started.attempt.id);
        assert_eq!(attempt.state, code_enrollment_attempt::State::Active);
    };
    if lose_commit_ack {
        storage.lose_next_prepared_commit_acknowledgement();
        let result = transport
            .complete_code_operation(context(), request.clone())
            .await;
        assert!(matches!(result, Err(error) if error.code == connectrpc::ErrorCode::Unavailable));
        assert!(transport.connections.renew(node, "old").is_ok());
        resume().await;
    } else {
        let observations = transport.connections.create_observations.read().await;
        let caller = tokio::spawn({
            let transport = Arc::clone(&transport);
            let context = context();
            let request = request.clone();
            async move { transport.complete_code_operation(context, request).await }
        });
        timeout(Duration::from_secs(5), async {
            while storage
                .authenticate_worker(&origin, &digest(candidate))
                .await
                .unwrap()
                .is_none()
            {
                sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        caller.abort();
        assert!(matches!(caller.await, Err(error) if error.is_cancelled()));
        drop(observations);
    }
    assert!(
        timeout(Duration::from_secs(5), subscription.next())
            .await
            .unwrap()
            .is_none()
    );

    // Simulate an old generation left in memory after an unconfirmed COMMIT.
    connect("unretired", old);
    let mut subscription = transport.connections.subscribe(node, "unretired").unwrap();
    let Reply::Completed { attempt, .. } = transport
        .complete_code_operation(context(), request.clone())
        .await
        .unwrap()
        .unwrap()
    else {
        panic!("expected the original completion");
    };
    assert_eq!(attempt.id, started.attempt.id);
    assert!(
        timeout(Duration::from_secs(5), subscription.next())
            .await
            .unwrap()
            .is_none()
    );

    connect("successor", digest(candidate));
    if lose_commit_ack {
        resume().await;
    }
    transport
        .complete_code_operation(context(), request)
        .await
        .unwrap()
        .unwrap();
    transport.connections.renew(node, "successor").unwrap();
    server.abort();
}
