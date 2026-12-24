use std::time::Duration;

use axum::Router;

use azami_config::ServerCredentialLifetimes;
use azami_protocol::{
    CODE_ENROLLMENT_CAPABILITY,
    azami::v1::{
        HandshakeRequest, HandshakeResponse, PeerCompatibility, code_enrollment_response,
        start_code_enrollment_response,
    },
};
use azami_storage::{MigrationMode, Storage};
use connectrpc::codec::{decode_proto, encode_proto};
use tokio::net::TcpListener;

use super::*;

async fn serve(router: Router) -> (String, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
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
async fn enrollment_advertises_only_on_tls_and_has_no_remote_approval_routes() {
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
    let candidate = "worker-candidate-fixture-long-value";
    let key = [42; 32];
    let authority = digest(operator);
    storage
        .configure_enrollment_registry(Some(&authority), Some(&key), false)
        .await
        .unwrap();
    let transport = Arc::new(
        WorkerTransport::new(
            Arc::clone(&storage),
            Duration::from_secs(30),
            ServerCredentialLifetimes::resolve(None).unwrap(),
            crate::config::TokenHashes::default(),
        )
        .with_code_enrollment(Some(key), false),
    );
    // The router uses the listener's known TLS state to form the canonical
    // request origin. Test the router using an in-process HTTP listener.
    let (tls_origin, tls) = serve(
        Arc::clone(&transport)
            .router(true)
            .layer(axum::Extension(Arc::clone(&transport))),
    )
    .await;
    let (plain_origin, plain) = serve(Arc::clone(&transport).router(false)).await;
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
            capabilities: vec![CODE_ENROLLMENT_CAPABILITY.into()],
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
            !reply
                .peer
                .capabilities
                .iter()
                .any(|cap| cap == "auth.enrollment")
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

    let mut request = StartCodeEnrollmentRequest {
        start_id: "test-start".into(),
        requester_proof: vec![7; 32],
        candidates: vec![azami_protocol::azami::v1::CodeEnrollmentCandidate {
            scope: EnrollmentScope::Client.into(),
            bearer_digest: digest(candidate).to_vec(),
            ..Default::default()
        }],
        ..Default::default()
    };
    let denied = rpc(&tls_origin, "CodeEnrollmentService/Start")
        .body(encode_proto(&request).unwrap())
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .bytes()
        .await
        .unwrap();
    let denied: StartCodeEnrollmentResponse = decode_proto(&denied).unwrap();
    assert!(
        matches!(
            denied.outcome,
            Some(start_code_enrollment_response::Outcome::Rejection(ref rejection))
                if rejection.code == code_enrollment_rejection::Code::InvalidRequest
        ),
        "{denied:?}"
    );
    request
        .candidates
        .push(azami_protocol::azami::v1::CodeEnrollmentCandidate {
            scope: EnrollmentScope::Worker.into(),
            bearer_digest: digest(candidate).to_vec(),
            ..Default::default()
        });
    let mixed = rpc(&tls_origin, "CodeEnrollmentService/Start")
        .body(encode_proto(&request).unwrap())
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .bytes()
        .await
        .unwrap();
    let mixed: StartCodeEnrollmentResponse = decode_proto(&mixed).unwrap();
    assert!(
        matches!(
            mixed.outcome,
            Some(start_code_enrollment_response::Outcome::Rejection(ref rejection))
                if rejection.code == code_enrollment_rejection::Code::InvalidRequest
        ),
        "{mixed:?}"
    );
    // The same start ID with only the Node candidate has no earlier reservation.
    request.candidates.remove(0);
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
    for method in ["Preview", "Decide", "ApprovalStatus", "CancelByOperator"] {
        let reply = rpc(&tls_origin, &format!("CodeEnrollmentService/{method}"))
            .bearer_auth(operator)
            .body(Vec::new())
            .send()
            .await
            .unwrap();
        assert_eq!(reply.status(), reqwest::StatusCode::NOT_FOUND, "{method}");
    }
    for (method, path) in [
        (reqwest::Method::DELETE, "/worker/registrations/node:local"),
        (
            reqwest::Method::DELETE,
            "/enrollment/clients/fixture-client",
        ),
        (reqwest::Method::GET, "/enrollment/client-self"),
    ] {
        let reply = http
            .request(method, format!("{tls_origin}{path}"))
            .bearer_auth(operator)
            .send()
            .await
            .unwrap();
        assert_eq!(reply.status(), reqwest::StatusCode::NOT_FOUND, "{path}");
    }

    let origin = tls_origin.replacen("http://", "https://", 1);
    let local = |request| {
        storage.code_enrollment(
            registry::Registry {
                origin: &origin,
                source: "local",
                code_key: &key,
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

    let attempt_proof = CodeEnrollmentProofRequest {
        attempt: Some(code_enrollment_proof_request::Attempt::AttemptId(
            started.attempt.attempt_id.clone(),
        )),
        requester_proof: vec![7; 32],
        ..Default::default()
    };
    let complete_body = encode_proto(&CompleteCodeEnrollmentRequest {
        proof: attempt_proof.clone().into(),
        candidates: vec![azami_protocol::azami::v1::CodeEnrollmentBearerProof {
            scope: EnrollmentScope::Worker.into(),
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

    assert_eq!(
        storage
            .authenticate_worker(&origin, &digest(candidate))
            .await
            .unwrap()
            .as_deref(),
        started.attempt.effects[0].node_id.as_deref()
    );
    let retired = http
        .post(format!("{tls_origin}/worker/pairing"))
        .bearer_auth(candidate)
        .send()
        .await
        .unwrap();
    assert_eq!(retired.status(), reqwest::StatusCode::NOT_FOUND);
    let revoke_context = Arc::new(WorkerTransport {
        enrollment_origin: Some(origin.clone()),
        local_enrollment_authority: Some(authority),
        ..WorkerTransport::new(
            Arc::clone(&storage),
            Duration::from_secs(30),
            ServerCredentialLifetimes::resolve(None).unwrap(),
            crate::config::TokenHashes::default(),
        )
    });
    let foreign_origin = "https://foreign.example";
    let foreign = "node:foreign";
    let local_node = "node:local";
    let generation = "fixture-generation";
    for (node, node_origin, worker) in [
        (foreign, foreign_origin, [44; 32]),
        (local_node, origin.as_str(), [46; 32]),
    ] {
        azami_storage::test_fixtures::seed_enrolled_worker(&storage, node, node_origin, &worker)
            .await
            .unwrap();
        revoke_context.connections.connect_generation(
            node,
            generation,
            Some(worker),
            Default::default(),
            vec![],
        );
    }
    for (node, presenter) in [(local_node, digest(candidate)), (foreign, authority)] {
        assert!(matches!(
            revoke_context
                .revoke_worker_locally(&origin, node, &presenter)
                .await,
            Err(LedgerError::RunActorRequired)
        ));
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
    assert!(
        revoke_context
            .revoke_worker_locally(&origin, local_node, &authority)
            .await
            .unwrap()
            .is_some()
    );
    assert!(
        revoke_context
            .revoke_worker_locally(&origin, local_node, &authority)
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        revoke_context
            .connections
            .renew(local_node, generation)
            .is_err()
    );
    let poll = rpc(&tls_origin, "CodeEnrollmentService/Poll")
        .body(encode_proto(&attempt_proof).unwrap())
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .bytes()
        .await
        .unwrap();
    let poll: CodeEnrollmentResponse = decode_proto(&poll).unwrap();
    assert!(
        matches!(poll.outcome, Some(code_enrollment_response::Outcome::Attempt(attempt))
            if attempt.state == code_enrollment_attempt::State::Active
                && attempt.effects == started.attempt.effects)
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
            ServerCredentialLifetimes::resolve(None).unwrap(),
            crate::config::TokenHashes::default(),
        )
        .with_code_enrollment(Some(key), false),
    );
    let (http_origin, server) = serve(Arc::clone(&transport).router(true)).await;
    let origin = http_origin.replacen("http://", "https://", 1);
    let context = || CodeContext {
        origin: origin.clone(),
        source: "127.0.0.1".into(),
        key,
    };
    storage
        .configure_enrollment_registry(Some(&authority), Some(&key), false)
        .await
        .unwrap();
    azami_storage::test_fixtures::seed_enrolled_worker(&storage, node, &origin, &old)
        .await
        .unwrap();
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
