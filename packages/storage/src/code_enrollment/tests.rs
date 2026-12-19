use super::*;
use crate::{MigrationMode, WorkerPairingOutcome};
use std::time::Duration;

const ORIGIN: &str = "https://enrollment.example:8443";
const KEY: Digest = [41; 32];
const OPERATOR: Digest = [42; 32];
const STATIC_WORKER: Digest = [43; 32];

async fn call(storage: &Storage, source: &str, request: Request<'_>) -> Verdict {
    storage
        .code_enrollment(
            Registry {
                origin: ORIGIN,
                source,
                code_key: &KEY,
                legacy_client: None,
            },
            request,
        )
        .await
        .unwrap()
}

fn start(id: &str, candidates: Vec<(Scope, Digest)>) -> Request<'_> {
    Request::Start(Start {
        id,
        candidates,
        requester: [11; 32],
        label: Some("fixture".into()),
        replacement: None,
        current_worker: None,
    })
}

fn proof(id: &str) -> Proof<'_> {
    Proof {
        lookup: Lookup::Attempt(id),
        requester: Some([11; 32]),
    }
}

fn started(response: Verdict) -> Started {
    match response {
        Ok(Reply::Started(started)) => started,
        Err(error) => panic!("start refused: {error}"),
        _ => panic!("expected Start response"),
    }
}

fn attempt(response: Verdict) -> Attempt {
    match response {
        Ok(Reply::Attempt(attempt) | Reply::Completed { attempt, .. }) => attempt,
        Err(error) => panic!("operation refused: {error}"),
        _ => panic!("expected attempt response"),
    }
}

async fn approve(storage: &Storage, started: &Started) {
    let code = started.code.as_deref().unwrap();
    let phrase = started.phrase.as_deref().unwrap();
    let preview = match call(
        storage,
        "approver",
        Request::Preview {
            authority: OPERATOR,
            code,
        },
    )
    .await
    {
        Ok(Reply::Preview(preview)) => preview,
        _ => panic!("expected approval preview"),
    };
    assert_eq!(preview.attempt.id, started.attempt.id);
    assert_eq!(preview.attempt.effects, started.attempt.effects);
    assert_eq!(preview.attempt.expires_at_ms, started.attempt.expires_at_ms);
    assert!(matches!(
        call(
            storage,
            "approver",
            Request::Decide {
                authority: OPERATOR,
                handle: &preview.handle,
                decision: Decision::Approve("WRONG"),
            }
        )
        .await,
        Err(Refusal::LookupRejected)
    ));
    let confirmed = attempt(
        call(
            storage,
            "approver",
            Request::Decide {
                authority: OPERATOR,
                handle: &preview.handle,
                decision: Decision::Approve(phrase),
            },
        )
        .await,
    );
    assert_eq!(confirmed.state, State::Approved);
    assert!(matches!(
        call(
            storage,
            "approver",
            Request::Preview {
                authority: OPERATOR,
                code,
            }
        )
        .await,
        Err(Refusal::LookupRejected)
    ));
    assert_eq!(
        attempt(
            call(
                storage,
                "approver",
                Request::ApprovalStatus {
                    authority: OPERATOR,
                    handle: &preview.handle,
                }
            )
            .await
        ),
        confirmed
    );
}

async fn enrolled_review(storage: &Storage, request: Request<'_>) -> Verdict {
    storage
        .code_enrollment_as(
            Registry {
                origin: ORIGIN,
                source: "enrolled-review",
                code_key: &KEY,
                legacy_client: None,
            },
            request,
            Approver::EnrolledClient,
        )
        .await
        .unwrap()
}

async fn check_static_client_boundary(storage: &Storage) {
    const ACTIVE: Digest = [18; 32];
    const CANDIDATE: Digest = [81; 32];
    let start_request = || start("legacy-client-boundary", vec![(Scope::Client, CANDIDATE)]);
    let registry = |legacy_client| Registry {
        origin: ORIGIN,
        source: "legacy-client-boundary",
        code_key: &KEY,
        legacy_client: Some(legacy_client),
    };
    assert!(matches!(
        storage
            .code_enrollment(registry(&CANDIDATE), start_request())
            .await
            .unwrap(),
        Err(Refusal::IntentConflict),
    ));
    let pending = started(call(storage, "legacy-client-boundary", start_request()).await);
    let id = &pending.attempt.id;
    for digest in [&ACTIVE, &CANDIDATE] {
        assert!(
            storage
                .configure_enrollment_registry(
                    Some(&OPERATOR),
                    Some(digest),
                    Some(&STATIC_WORKER),
                    Some(&KEY),
                    false,
                )
                .await
                .is_err()
        );
    }
    db::clear_review_fixture_budget(storage, &OPERATOR).await;
    approve(storage, &pending).await;
    assert!(matches!(
        storage
            .code_enrollment(registry(&CANDIDATE), start_request())
            .await
            .unwrap(),
        Err(Refusal::IntentConflict),
    ));
    assert!(matches!(
        storage
            .code_enrollment(
                registry(&CANDIDATE),
                Request::Complete(proof(id), vec![(Scope::Client, CANDIDATE)]),
            )
            .await
            .unwrap(),
        Err(Refusal::IntentConflict),
    ));
    assert_eq!(
        attempt(
            call(
                storage,
                "legacy-client-boundary",
                Request::Resume(proof(id))
            )
            .await
        )
        .state,
        State::Approved
    );

    db::set_fixture_deadline(storage, id, 0).await;
    for authority in [ACTIVE, [82; 32]] {
        let reference = handle(&authority, ORIGIN, id);
        for request in [
            Request::Preview {
                authority,
                code: pending.code.as_deref().unwrap(),
            },
            Request::Decide {
                authority,
                handle: &reference,
                decision: Decision::Deny,
            },
            Request::ApprovalStatus {
                authority,
                handle: &reference,
            },
            Request::CancelByOperator { authority, id },
        ] {
            assert!(matches!(
                storage
                    .code_enrollment_as(registry(&ACTIVE), request, Approver::EnrolledClient)
                    .await
                    .unwrap(),
                Err(Refusal::AuthorityRejected),
            ));
            let mut tx = storage.begin_ledger_write().await.unwrap();
            let row = db::lookup(&mut tx, ORIGIN, Lookup::Attempt(id))
                .await
                .unwrap()
                .unwrap();
            assert_eq!(row.state, State::Approved);
            assert!(db::is_reserved(&mut tx, &CANDIDATE).await.unwrap());
            tx.finish(Ok(())).await.unwrap();
        }
    }
    assert_eq!(
        attempt(
            call(
                storage,
                "legacy-client-boundary",
                Request::Resume(proof(id))
            )
            .await
        )
        .state,
        State::Expired
    );
}

async fn check_enrolled_scope(storage: &Storage, current_id: &str) {
    const CLIENT: Digest = [18; 32];
    for (id, candidates) in [
        ("client-only", vec![(Scope::Client, [75; 32])]),
        (
            "combined",
            vec![(Scope::Client, [76; 32]), (Scope::Worker, [77; 32])],
        ),
    ] {
        let pending = started(call(storage, id, start(id, candidates.clone())).await);
        let attempt_id = &pending.attempt.id;
        let reference = handle(&CLIENT, ORIGIN, attempt_id);
        db::set_fixture_deadline(storage, attempt_id, 0).await;
        let mut expected = pending.attempt.clone();
        expected.expires_at_ms = 0;
        for request in [
            Request::Preview {
                authority: CLIENT,
                code: pending.code.as_deref().unwrap(),
            },
            Request::ApprovalStatus {
                authority: CLIENT,
                handle: &reference,
            },
            Request::Decide {
                authority: CLIENT,
                handle: &reference,
                decision: Decision::Approve(pending.phrase.as_deref().unwrap()),
            },
            Request::CancelByOperator {
                authority: CLIENT,
                id: attempt_id,
            },
        ] {
            // An unavailable review budget can obscure later checks for the same
            // credential. Use a fresh budget before exercising the next entry.
            db::clear_review_fixture_budget(storage, &CLIENT).await;
            assert!(matches!(
                enrolled_review(storage, request).await,
                Err(Refusal::LookupRejected)
            ));
            let mut tx = storage.begin_ledger_write().await.unwrap();
            let row = db::lookup(&mut tx, ORIGIN, Lookup::Attempt(attempt_id))
                .await
                .unwrap()
                .unwrap();
            assert_eq!(row.attempt(), expected);
            for (_, digest) in &candidates {
                assert!(db::is_reserved(&mut tx, digest).await.unwrap());
            }
            tx.finish(Ok(())).await.unwrap();
        }
        assert_eq!(
            attempt(call(storage, id, Request::Cancel(proof(attempt_id))).await).state,
            State::Expired,
        );
    }

    db::clear_review_fixture_budget(storage, &CLIENT).await;
    let credentials = vec![(Scope::Worker, [78; 32])];
    let pending = started(
        call(
            storage,
            "worker-only",
            start("worker-only", credentials.clone()),
        )
        .await,
    );
    let attempt_id = &pending.attempt.id;
    let Ok(Reply::Preview(preview)) = enrolled_review(
        storage,
        Request::Preview {
            authority: CLIENT,
            code: pending.code.as_deref().unwrap(),
        },
    )
    .await
    else {
        panic!("an enrolled Client can preview a Worker-only attempt");
    };
    let authorized = enrolled_review(
        storage,
        Request::Decide {
            authority: CLIENT,
            handle: &preview.handle,
            decision: Decision::Approve(pending.phrase.as_deref().unwrap()),
        },
    )
    .await;
    assert_eq!(attempt(authorized).state, State::Approved);
    let activated = attempt(
        call(
            storage,
            "worker-only",
            Request::Complete(proof(attempt_id), credentials),
        )
        .await,
    );
    assert_eq!(activated.state, State::Active);
    let node = activated.effects[0].node_id.as_deref().unwrap();
    assert_eq!(
        attempt(
            enrolled_review(
                storage,
                Request::ApprovalStatus {
                    authority: CLIENT,
                    handle: &preview.handle,
                }
            )
            .await
        )
        .state,
        State::Active
    );
    for invalid in [[78; 32], [97; 32], OPERATOR] {
        for request in [
            Request::Preview {
                authority: invalid,
                code: "unused",
            },
            Request::ApprovalStatus {
                authority: invalid,
                handle: &preview.handle,
            },
            Request::Decide {
                authority: invalid,
                handle: &preview.handle,
                decision: Decision::Deny,
            },
            Request::CancelByOperator {
                authority: invalid,
                id: attempt_id,
            },
        ] {
            assert!(matches!(
                enrolled_review(storage, request).await,
                Err(Refusal::AuthorityRejected)
            ));
        }
    }
    assert!(matches!(
        storage
            .code_enrollment_as(
                Registry {
                    origin: "https://other.example",
                    source: "wrong-origin",
                    code_key: &KEY,
                    legacy_client: None,
                },
                Request::ApprovalStatus {
                    authority: CLIENT,
                    handle: &preview.handle
                },
                Approver::EnrolledClient,
            )
            .await
            .unwrap(),
        Err(Refusal::AuthorityRejected),
    ));
    let cancellable = started(
        call(
            storage,
            "worker-cancel",
            start("worker-cancel", vec![(Scope::Worker, [79; 32])]),
        )
        .await,
    );
    assert_eq!(
        attempt(
            enrolled_review(
                storage,
                Request::CancelByOperator {
                    authority: CLIENT,
                    id: &cancellable.attempt.id,
                }
            )
            .await
        )
        .state,
        State::Cancelled
    );

    assert!(
        storage
            .revoke_worker_as_client(node, "https://other.example", &CLIENT)
            .await
            .is_err()
    );
    const OTHER_ORIGIN: &str = "https://other.example";
    const OTHER_NODE: &str = "node:foreign";
    let pairing = [83; 32];
    let worker = [84; 32];
    assert!(
        storage
            .create_worker_pairing(OTHER_NODE, OTHER_ORIGIN, &pairing, Duration::from_secs(60))
            .await
            .unwrap()
    );
    assert_eq!(
        storage
            .redeem_worker_pairing(OTHER_ORIGIN, &pairing, &worker)
            .await
            .unwrap(),
        WorkerPairingOutcome::Enrolled(OTHER_NODE.into())
    );
    assert!(matches!(
        storage
            .revoke_worker_as_client(OTHER_NODE, ORIGIN, &CLIENT)
            .await,
        Err(LedgerError::RunActorRequired)
    ));
    assert_eq!(
        storage
            .authenticate_worker(OTHER_ORIGIN, &worker)
            .await
            .unwrap()
            .as_deref(),
        Some(OTHER_NODE)
    );
    assert!(
        storage
            .revoke_worker_as_client(node, ORIGIN, &CLIENT)
            .await
            .unwrap()
    );
    assert!(
        !storage
            .revoke_worker_as_client(node, ORIGIN, &CLIENT)
            .await
            .unwrap()
    );
    assert_eq!(
        storage
            .authenticate_worker(ORIGIN, &[78; 32])
            .await
            .unwrap(),
        None
    );

    assert_eq!(
        storage
            .enrolled_client_status(ORIGIN, current_id)
            .await
            .unwrap(),
        ClientStatus::Active
    );
    assert_eq!(
        storage
            .enrolled_client_status(ORIGIN, "other")
            .await
            .unwrap(),
        ClientStatus::Unknown
    );
    assert!(
        !storage
            .revoke_own_enrolled_client(ORIGIN, "other", &CLIENT)
            .await
            .unwrap()
    );
    assert!(
        !storage
            .revoke_own_enrolled_client("https://other.example", current_id, &CLIENT)
            .await
            .unwrap()
    );
    assert!(
        !storage
            .revoke_own_enrolled_client(ORIGIN, current_id, &OPERATOR)
            .await
            .unwrap()
    );
    assert!(
        storage
            .revoke_own_enrolled_client(ORIGIN, current_id, &CLIENT)
            .await
            .unwrap()
    );
    assert!(
        !storage
            .revoke_own_enrolled_client(ORIGIN, current_id, &CLIENT)
            .await
            .unwrap()
    );
    assert_eq!(
        storage
            .enrolled_client_status(ORIGIN, current_id)
            .await
            .unwrap(),
        ClientStatus::Revoked
    );
    assert!(matches!(
        enrolled_review(
            storage,
            Request::ApprovalStatus {
                authority: CLIENT,
                handle: &preview.handle
            }
        )
        .await,
        Err(Refusal::AuthorityRejected),
    ));
}

async fn check_registry(url: &str) {
    let storage = Storage::open_ledger(url, MigrationMode::Explicit)
        .await
        .unwrap();
    storage
        .configure_enrollment_registry(
            Some(&OPERATOR),
            None,
            Some(&STATIC_WORKER),
            Some(&KEY),
            false,
        )
        .await
        .unwrap();
    let legacy = [12; 32];
    assert!(
        storage
            .create_worker_pairing("legacy", ORIGIN, &[13; 32], Duration::from_secs(60))
            .await
            .unwrap()
    );
    assert_eq!(
        storage
            .redeem_worker_pairing(ORIGIN, &[13; 32], &legacy)
            .await
            .unwrap(),
        WorkerPairingOutcome::Enrolled("legacy".into())
    );
    assert!(matches!(
        call(
            &storage,
            "legacy-digest",
            start("legacy-conflict", vec![(Scope::Client, legacy)])
        )
        .await,
        Err(Refusal::IntentConflict)
    ));
    assert!(matches!(
        call(
            &storage,
            "static-digest",
            start("static-conflict", vec![(Scope::Worker, STATIC_WORKER)])
        )
        .await,
        Err(Refusal::IntentConflict)
    ));

    let candidates = vec![(Scope::Client, [18; 32]), (Scope::Worker, [19; 32])];
    let (left, right) = tokio::join!(
        call(&storage, "left", start("left", candidates.clone())),
        call(&storage, "right", start("right", candidates.clone())),
    );
    let (winner, id, peer) = match (left, right) {
        (Ok(reply), Err(Refusal::IntentConflict)) => (started(Ok(reply)), "left", "left"),
        (Err(Refusal::IntentConflict), Ok(reply)) => (started(Ok(reply)), "right", "right"),
        _ => panic!("only one intent can reserve these candidates"),
    };
    let replay = started(call(&storage, peer, start(id, candidates.clone())).await);
    assert_eq!(replay.attempt, winner.attempt);
    assert_eq!(replay.code, winner.code);
    let winner_id = &winner.attempt.id;
    assert!(matches!(
        call(
            &storage,
            "poll",
            Request::Poll(Proof {
                lookup: Lookup::Attempt(winner_id),
                requester: Some([99; 32]),
            })
        )
        .await,
        Err(Refusal::RequesterProofRejected)
    ));
    assert!(matches!(
        call(&storage, "poll", Request::Poll(proof(winner_id))).await,
        Err(Refusal::SlowDown(10_000))
    ));
    approve(&storage, &winner).await;
    assert!(matches!(
        call(
            &storage,
            "complete",
            Request::Complete(proof(winner_id), candidates[..1].to_vec())
        )
        .await,
        Err(Refusal::CandidateProofRejected)
    ));
    assert!(
        !storage
            .authenticate_enrolled_client(ORIGIN, &[18; 32])
            .await
            .unwrap()
    );

    // Force the second scope insert to conflict after the Client insert.
    let node = winner.attempt.effects[1].node_id.as_deref().unwrap();
    assert!(
        storage
            .create_worker_pairing(node, ORIGIN, &[21; 32], Duration::from_secs(60))
            .await
            .unwrap()
    );
    assert!(
        storage
            .code_enrollment(
                Registry {
                    origin: ORIGIN,
                    source: "complete",
                    code_key: &KEY,
                    legacy_client: None,
                },
                Request::Complete(proof(winner_id), candidates.clone())
            )
            .await
            .is_err()
    );
    assert!(
        !storage
            .authenticate_enrolled_client(ORIGIN, &[18; 32])
            .await
            .unwrap()
    );
    assert_eq!(
        attempt(call(&storage, "complete", Request::Resume(proof(winner_id))).await).state,
        State::Approved
    );
    let invalid = || Proof {
        lookup: Lookup::Attempt(winner_id),
        requester: Some([99; 32]),
    };
    for _ in 0..30 {
        assert!(matches!(
            call(&storage, "cancel", Request::Cancel(invalid())).await,
            Err(Refusal::RequesterProofRejected)
        ));
    }
    assert!(matches!(
        call(&storage, "cancel", Request::Cancel(invalid())).await,
        Err(Refusal::Capacity(_))
    ));
    assert_eq!(
        attempt(call(&storage, "cancel", Request::Cancel(proof(winner_id))).await).state,
        State::Cancelled
    );

    let enrolled = started(call(&storage, "retry", start("retry", candidates.clone())).await);
    approve(&storage, &enrolled).await;
    let enrolled_id = &enrolled.attempt.id;
    let (left, right) = tokio::join!(
        call(
            &storage,
            "complete",
            Request::Complete(proof(enrolled_id), candidates.clone())
        ),
        call(
            &storage,
            "complete",
            Request::Complete(proof(enrolled_id), candidates.clone())
        ),
    );
    assert_eq!(attempt(left), attempt(right));
    let active = attempt(call(&storage, "complete", Request::Resume(proof(enrolled_id))).await);
    assert_eq!(active.state, State::Active);
    assert!(
        storage
            .authenticate_enrolled_client(ORIGIN, &[18; 32])
            .await
            .unwrap()
    );
    assert!(
        !storage
            .authenticate_enrolled_client("https://enrollment.example", &[18; 32])
            .await
            .unwrap()
    );
    let enrolled_node = active.effects[1].node_id.as_deref().unwrap();
    assert_eq!(
        storage
            .authenticate_worker(ORIGIN, &[19; 32])
            .await
            .unwrap()
            .as_deref(),
        Some(enrolled_node)
    );
    assert!(
        storage
            .revoke_worker_registration(enrolled_node)
            .await
            .unwrap()
    );
    assert_eq!(
        attempt(call(&storage, "complete", Request::Resume(proof(enrolled_id))).await),
        active
    );
    assert_eq!(
        attempt(
            call(
                &storage,
                "complete",
                Request::Complete(proof(enrolled_id), candidates.clone()),
            )
            .await
        ),
        active
    );
    assert_eq!(
        started(call(&storage, "retry", start("retry", candidates.clone())).await).attempt,
        active
    );
    assert_eq!(
        storage
            .authenticate_worker(ORIGIN, &[19; 32])
            .await
            .unwrap(),
        None
    );
    assert!(
        storage
            .authenticate_enrolled_client(ORIGIN, &[18; 32])
            .await
            .unwrap()
    );
    assert!(matches!(
        call(
            &storage,
            "retained",
            start("retained", vec![(Scope::Client, [19; 32])])
        )
        .await,
        Err(Refusal::IntentConflict)
    ));

    for index in 0..3 {
        let id = format!("start-window-{index}");
        let row = started(
            call(
                &storage,
                "constrained",
                start(&id, vec![(Scope::Client, [30 + index; 32])]),
            )
            .await,
        );
        assert_eq!(row.attempt.state, State::Pending);
    }
    assert!(matches!(
        call(
            &storage,
            "constrained",
            start("fourth", vec![(Scope::Client, [39; 32])])
        )
        .await,
        Err(Refusal::Capacity(_))
    ));

    let pending = started(
        call(
            &storage,
            "expiring",
            start("expired", vec![(Scope::Client, [51; 32])]),
        )
        .await,
    );
    db::set_fixture_deadline(&storage, &pending.attempt.id, 0).await;
    assert_eq!(
        attempt(
            call(
                &storage,
                "expired",
                Request::Poll(proof(&pending.attempt.id)),
            )
            .await
        )
        .state,
        State::Expired
    );
    assert_eq!(
        started(
            call(
                &storage,
                "expiring",
                start("new", vec![(Scope::Client, [51; 32])])
            )
            .await
        )
        .attempt
        .state,
        State::Pending
    );

    let pending = started(
        call(
            &storage,
            "code-key",
            start("code-key", vec![(Scope::Client, [61; 32])]),
        )
        .await,
    );
    for key in [[92; 32], KEY] {
        storage
            .configure_enrollment_registry(
                Some(&OPERATOR),
                None,
                Some(&STATIC_WORKER),
                Some(&key),
                false,
            )
            .await
            .unwrap();
    }
    let old = started(
        call(
            &storage,
            "code-key",
            start("code-key", vec![(Scope::Client, [61; 32])]),
        )
        .await,
    );
    assert_eq!(old.attempt.id, pending.attempt.id);
    assert_eq!(old.attempt.state, State::Expired);
    assert!(old.code.is_none());
    assert_eq!(
        attempt(call(&storage, "code-key", Request::Poll(proof(&old.attempt.id))).await),
        old.attempt
    );
    assert!(
        storage
            .authenticate_enrolled_client(ORIGIN, &[18; 32])
            .await
            .unwrap()
    );

    db::set_fixture_deadline(&storage, enrolled_id, 0).await;
    assert!(matches!(
        call(&storage, "elapsed", Request::Resume(proof(enrolled_id))).await,
        Err(Refusal::RequesterProofRejected)
    ));
    assert!(
        storage
            .authenticate_enrolled_client(ORIGIN, &[18; 32])
            .await
            .unwrap()
    );

    db::set_fixture_deadline(&storage, enrolled_id, active.expires_at_ms).await;

    check_static_client_boundary(&storage).await;
    check_enrolled_scope(&storage, &active.effects[0].credential_id).await;

    let fresh = [90; 32];
    storage
        .configure_enrollment_registry(Some(&fresh), None, None, Some(&KEY), true)
        .await
        .unwrap();
    drop(storage);
    let restored = Storage::open_ledger(url, MigrationMode::Explicit)
        .await
        .unwrap();
    assert!(
        restored
            .configure_enrollment_registry(Some(&fresh), None, None, Some(&KEY), false)
            .await
            .is_err()
    );
    assert!(
        !restored
            .authenticate_enrolled_client(ORIGIN, &[18; 32])
            .await
            .unwrap()
    );
    assert!(matches!(
        call(&restored, "restore", Request::Resume(proof(enrolled_id))).await,
        Err(Refusal::RegistryUnavailable)
    ));
    assert!(!restored.reset_enrollment_registry(&OPERATOR).await.unwrap());
    assert!(restored.reset_enrollment_registry(&fresh).await.unwrap());
    assert!(restored.reset_enrollment_registry(&fresh).await.unwrap());
    restored
        .configure_enrollment_registry(Some(&fresh), None, None, Some(&KEY), false)
        .await
        .unwrap();
    assert!(
        !restored
            .authenticate_enrolled_client(ORIGIN, &[18; 32])
            .await
            .unwrap()
    );
    assert_eq!(
        attempt(call(&restored, "restore", Request::Resume(proof(enrolled_id))).await),
        active
    );
    assert_eq!(
        restored.authenticate_worker(ORIGIN, &legacy).await.unwrap(),
        None
    );
    assert!(
        restored
            .configure_enrollment_registry(
                Some(&fresh),
                None,
                Some(&STATIC_WORKER),
                Some(&KEY),
                false
            )
            .await
            .is_err()
    );
    let second = [91; 32];
    restored
        .configure_enrollment_registry(Some(&second), None, None, Some(&KEY), true)
        .await
        .unwrap();
    assert!(!restored.reset_enrollment_registry(&OPERATOR).await.unwrap());
    assert!(!restored.reset_enrollment_registry(&fresh).await.unwrap());
    #[cfg(feature = "test-fixtures")]
    {
        restored.lose_next_prepared_commit_acknowledgement();
        assert!(matches!(
            restored.reset_enrollment_registry(&second).await,
            Err(LedgerError::CommitUnknown)
        ));
    }
    #[cfg(not(feature = "test-fixtures"))]
    assert!(restored.reset_enrollment_registry(&second).await.unwrap());
    drop(restored);
    let reopened = Storage::open_ledger(url, MigrationMode::Explicit)
        .await
        .unwrap();
    assert!(reopened.reset_enrollment_registry(&second).await.unwrap());
    reopened
        .configure_enrollment_registry(Some(&second), None, None, Some(&KEY), false)
        .await
        .unwrap();
    let third = [92; 32];
    reopened
        .configure_enrollment_registry(Some(&third), None, None, Some(&KEY), true)
        .await
        .unwrap();
    for retired in [OPERATOR, fresh] {
        assert!(!reopened.reset_enrollment_registry(&retired).await.unwrap());
    }
    assert!(reopened.reset_enrollment_registry(&third).await.unwrap());
}

#[tokio::test]
async fn sqlite_resume_distinguishes_expired_approval_from_an_invalid_proof() {
    let directory = tempfile::tempdir().unwrap();
    let url = format!(
        "sqlite://{}?mode=rwc",
        directory.path().join("ledger.db").display()
    );
    let storage = Storage::open_ledger(&url, MigrationMode::Explicit)
        .await
        .unwrap();
    storage
        .configure_enrollment_registry(Some(&OPERATOR), None, None, Some(&KEY), false)
        .await
        .unwrap();
    let approved = started(
        call(
            &storage,
            "expired-approval",
            start("expired-approval", vec![(Scope::Client, [57; 32])]),
        )
        .await,
    );
    approve(&storage, &approved).await;
    db::set_fixture_deadline(&storage, &approved.attempt.id, 0).await;
    assert_eq!(
        attempt(
            call(
                &storage,
                "expired-approval",
                Request::Resume(proof(&approved.attempt.id))
            )
            .await
        )
        .state,
        State::Expired
    );
    let mut wrong = proof(&approved.attempt.id);
    wrong.requester = Some([14; 32]);
    assert!(matches!(
        call(&storage, "expired-approval", Request::Resume(wrong)).await,
        Err(Refusal::RequesterProofRejected)
    ));
}

#[tokio::test]
async fn sqlite_code_enrollment_registry() {
    let dir = tempfile::tempdir().unwrap();
    check_registry(&format!(
        "sqlite://{}?mode=rwc",
        dir.path().join("registry.db").display()
    ))
    .await;
}

#[tokio::test]
#[ignore = "requires a dedicated disposable PostgreSQL database supplied by CI"]
async fn postgres_code_enrollment_registry() {
    check_registry(&crate::test_postgres_url("AZAMI_TEST_POSTGRES_CODE_ENROLLMENT_URL").unwrap())
        .await;
}
