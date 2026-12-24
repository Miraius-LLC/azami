use super::*;
use crate::MigrationMode;

const ORIGIN: &str = "https://enrollment.example:8443";
const KEY: Digest = [41; 32];
const OPERATOR: Digest = [42; 32];

async fn call(storage: &Storage, source: &str, request: Request<'_>) -> Verdict {
    storage
        .code_enrollment(
            Registry {
                origin: ORIGIN,
                source,
                code_key: &KEY,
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

async fn seed_coordinator_inventory(storage: &Storage, node: &str) {
    use crate::{LedgerActor, MemberRebind, NewLedgerEvent, RebindAuthority, TeamRename};
    use azami_formation::{
        FormationDefinition, MemberId, RoleId, RunEvent, RunId, RunStart, RunTransition,
        SeatBinding, SeatingActor, SeatingChange, TeamName,
    };

    let _reader = storage.register_ledger_reader().await.unwrap();
    let owner = "inventory-owner";
    let actor = SeatingActor::Operator {
        operator_id: owner.into(),
    };
    for (team, lead_node, closed) in [
        ("renamed", node, false),
        ("closed", node, true),
        ("member-only", "another-node", false),
    ] {
        let run = RunId(format!("run:{team}"));
        let event = |stage: &str, command: &str, transition| NewLedgerEvent {
            event_id: format!("{team}-{stage}"),
            occurred_at: 1,
            source_at: None,
            actor: LedgerActor::default(),
            node_id: None,
            command_id: Some(command.into()),
            causation_id: None,
            event: RunEvent {
                run: run.clone(),
                transition,
            },
        };
        let binding = |node: &str, pane: &str| SeatBinding {
            node_id: node.into(),
            pane_id: pane.into(),
            session_id: pane.into(),
            window_id: None,
        };
        let seating = |role: &str, member: &str, node: &str| {
            RunTransition::ChangeSeat(SeatingChange::Add {
                role: RoleId(role.into()),
                member: MemberId(member.into()),
                binding: binding(node, member),
            })
        };
        let start = RunTransition::StartWithSeating {
            start: Box::new(RunStart {
                definition: FormationDefinition::from_toml(
                    "version = 1\nid = 'team'\ncoordinator = 'chair'\n[[roles]]\nid = 'chair'\n[[roles]]\nid = 'reviewer'\n",
                ).unwrap(),
                definition_digest: "fixture".into(),
                azami_version: "test".into(),
                policy_version: "1".into(),
                enrolled_create: None,
            }),
            operator_id: owner.into(),
            communication_tag: None,
            source_run: None,
            seats: 2,
            name: Some(TeamName::parse(team).unwrap()),
        };
        storage
            .append_seating_command(
                &[
                    event("start", team, start),
                    event(
                        "chair",
                        team,
                        seating("chair", "coordinator-member", lead_node),
                    ),
                    event(
                        "reviewer",
                        team,
                        seating("reviewer", "ordinary-member", node),
                    ),
                ],
                &actor,
                None,
                |_| true,
            )
            .await
            .unwrap();
        if closed {
            storage
                .append_run_end(
                    &event("end", "close-inventory-team", RunTransition::End),
                    &actor,
                    None,
                )
                .await
                .unwrap();
        } else if team == "renamed" {
            storage
                .rebind_member(
                    MemberRebind {
                        run: &run,
                        member: &MemberId("coordinator-member".into()),
                        previous_placement: &format!("{team}-chair"),
                        destination: &SeatBinding {
                            session_id: "new-session".into(),
                            ..binding(node, "coordinator-member")
                        },
                        binding_revision: "new-revision",
                        command_id: "rebind-inventory-team",
                        occurred_at: 2,
                    },
                    RebindAuthority::Owner(owner),
                    async |_| Ok(((), Ok(()))),
                )
                .await
                .unwrap();
            storage
                .rename_team(
                    TeamRename {
                        run: &run,
                        command_id: "rename-inventory-team",
                        occurred_at: 3,
                        name: &TeamName::parse("current-name").unwrap(),
                        actor: &actor,
                        member: None,
                    },
                    || Ok(()),
                )
                .await
                .unwrap();
        }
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

async fn check_local_authority(storage: &Storage, current_id: &str) {
    const CLIENT: Digest = [18; 32];
    for (id, candidates) in [
        ("client-only", vec![(Scope::Client, [75; 32])]),
        ("worker-only-expired", vec![(Scope::Worker, [80; 32])]),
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
            assert!(matches!(
                call(storage, "unprivileged-review", request).await,
                Err(Refusal::AuthorityRejected)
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

    db::clear_review_fixture_budget(storage, &OPERATOR).await;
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
    let Ok(Reply::Preview(preview)) = call(
        storage,
        "local-review",
        Request::Preview {
            authority: OPERATOR,
            code: pending.code.as_deref().unwrap(),
        },
    )
    .await
    else {
        panic!("the local administrator can preview a Worker-only attempt");
    };
    let authorized = call(
        storage,
        "local-review",
        Request::Decide {
            authority: OPERATOR,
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
            call(
                storage,
                "local-review",
                Request::ApprovalStatus {
                    authority: OPERATOR,
                    handle: &preview.handle,
                }
            )
            .await
        )
        .state,
        State::Active
    );
    for invalid in [[78; 32], [97; 32], CLIENT] {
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
                call(storage, "unprivileged-review", request).await,
                Err(Refusal::AuthorityRejected)
            ));
        }
    }
    assert!(matches!(
        storage
            .code_enrollment(
                Registry {
                    origin: "https://other.example",
                    source: "wrong-origin",
                    code_key: &KEY,
                },
                Request::ApprovalStatus {
                    authority: OPERATOR,
                    handle: &preview.handle
                },
            )
            .await
            .unwrap(),
        Err(Refusal::LookupRejected),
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
            call(
                storage,
                "local-review",
                Request::CancelByOperator {
                    authority: OPERATOR,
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
            .revoke_worker_as_bootstrap(node, "https://other.example", &OPERATOR)
            .await
            .is_err()
    );
    const OTHER_ORIGIN: &str = "https://other.example";
    const OTHER_NODE: &str = "node:foreign";
    let worker = [84; 32];
    crate::test_fixtures::seed_enrolled_worker(storage, OTHER_NODE, OTHER_ORIGIN, &worker)
        .await
        .unwrap();
    assert!(matches!(
        storage
            .revoke_worker_as_bootstrap(OTHER_NODE, ORIGIN, &OPERATOR)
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
    seed_coordinator_inventory(storage, node).await;
    storage
        .set_worker_display_name(node, ORIGIN, &[78; 32], Some("Test workstation"))
        .await
        .unwrap();
    let inventory = storage.node_inventory(ORIGIN, "").await.unwrap();
    assert!(inventory.entries.iter().all(|entry| entry.id != OTHER_NODE));
    let listed = inventory
        .entries
        .iter()
        .find(|entry| entry.id == node)
        .unwrap();
    assert_eq!(listed.display_name.as_deref(), Some("Test workstation"));
    let [listed_team] = listed.coordinator_teams.as_slice() else {
        panic!("expected only the active Team this Node coordinates");
    };
    assert_eq!(listed_team.team_name.as_deref(), Some("current-name"));
    assert_eq!(listed_team.run_id, "run:renamed");
    assert_eq!(listed_team.member_id, "coordinator-member");
    let affected = storage
        .revoke_worker_as_bootstrap(node, ORIGIN, &OPERATOR)
        .await
        .unwrap()
        .unwrap();
    let [affected_team] = affected.as_slice() else {
        panic!("expected only the affected coordinator");
    };
    assert_eq!(affected_team.team_name, listed_team.team_name);
    assert_eq!(affected_team.run_id, listed_team.run_id);
    assert_eq!(affected_team.member_id, listed_team.member_id);
    let after = storage.node_inventory(ORIGIN, "").await.unwrap();
    let revoked = after.entries.iter().find(|entry| entry.id == node).unwrap();
    assert_eq!(revoked.state, "revoked_recovery_pending");
    assert_eq!(revoked.display_name, listed.display_name);
    let [team] = revoked.coordinator_teams.as_slice() else {
        panic!("expected only the coordinator still awaiting recovery");
    };
    assert_eq!(team.run_id, affected_team.run_id);
    assert_eq!(team.member_id, affected_team.member_id);
    assert!(
        storage
            .revoke_worker_as_bootstrap(node, ORIGIN, &OPERATOR)
            .await
            .unwrap()
            .is_none()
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
            .revoke_enrolled_client(ORIGIN, "other", &OPERATOR)
            .await
            .unwrap()
    );
    assert!(
        !storage
            .revoke_enrolled_client("https://other.example", current_id, &OPERATOR)
            .await
            .unwrap()
    );
    assert!(
        !storage
            .revoke_enrolled_client(ORIGIN, current_id, &CLIENT)
            .await
            .unwrap()
    );
    assert!(
        storage
            .revoke_enrolled_client(ORIGIN, current_id, &OPERATOR)
            .await
            .unwrap()
    );
    assert!(
        !storage
            .revoke_enrolled_client(ORIGIN, current_id, &OPERATOR)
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
        call(
            storage,
            "revoked-review",
            Request::ApprovalStatus {
                authority: CLIENT,
                handle: &preview.handle
            }
        )
        .await,
        Err(Refusal::AuthorityRejected),
    ));
}

async fn check_changed_approval_authority(storage: &Storage) {
    const DIGEST: Digest = [83; 32];
    let credentials = vec![(Scope::Worker, DIGEST)];
    let source = "changed-approval-authority";
    let pending = started(call(storage, source, start(source, credentials.clone())).await);
    db::clear_review_fixture_budget(storage, &OPERATOR).await;
    approve(storage, &pending).await;
    db::clear_review_fixture_budget(storage, &OPERATOR).await;

    let id = pending.attempt.id.as_str();
    let mut tx = storage.begin_ledger_write().await.unwrap();
    let mut row = db::lookup(&mut tx, ORIGIN, Lookup::Attempt(id))
        .await
        .unwrap()
        .unwrap();
    let mut retired = serde_json::to_value(&row.record).unwrap();
    retired["approved_by_client"] = serde_json::json!("obsolete-client");
    assert!(serde_json::from_value::<Record>(retired).is_err());

    row.record.authority = Some([84; 32]);
    db::save(&mut tx, &row, true).await.unwrap();
    tx.finish(Ok(())).await.unwrap();

    assert!(matches!(
        call(storage, source, Request::Complete(proof(id), credentials)).await,
        Err(Refusal::AuthorityRejected)
    ));
    assert_eq!(
        attempt(call(storage, source, Request::Resume(proof(id))).await).state,
        State::Cancelled
    );
    assert!(
        storage
            .authenticate_worker(ORIGIN, &DIGEST)
            .await
            .unwrap()
            .is_none()
    );
    let mut tx = storage.begin_ledger_write().await.unwrap();
    assert!(!db::is_reserved(&mut tx, &DIGEST).await.unwrap());
    tx.finish(Ok(())).await.unwrap();
}

async fn check_registry(url: &str) {
    let storage = Storage::open_ledger(url, MigrationMode::Explicit)
        .await
        .unwrap();
    storage
        .configure_enrollment_registry(Some(&OPERATOR), Some(&KEY), false)
        .await
        .unwrap();
    let existing = [12; 32];
    crate::test_fixtures::seed_enrolled_worker(&storage, "existing-node", ORIGIN, &existing)
        .await
        .unwrap();
    assert!(matches!(
        call(
            &storage,
            "existing-digest",
            start("worker-digest-conflict", vec![(Scope::Client, existing)])
        )
        .await,
        Err(Refusal::IntentConflict)
    ));
    assert!(matches!(
        call(
            &storage,
            "bootstrap-digest",
            start("authority-conflict", vec![(Scope::Worker, OPERATOR)])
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
    crate::test_fixtures::seed_enrolled_worker(&storage, node, ORIGIN, &[21; 32])
        .await
        .unwrap();
    assert!(
        storage
            .code_enrollment(
                Registry {
                    origin: ORIGIN,
                    source: "complete",
                    code_key: &KEY,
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
            .configure_enrollment_registry(Some(&OPERATOR), Some(&key), false)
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

    check_changed_approval_authority(&storage).await;
    check_local_authority(&storage, &active.effects[0].credential_id).await;

    let fresh = [90; 32];
    storage
        .configure_enrollment_registry(Some(&fresh), Some(&KEY), true)
        .await
        .unwrap();
    drop(storage);
    let restored = Storage::open_ledger(url, MigrationMode::Explicit)
        .await
        .unwrap();
    assert!(
        restored
            .configure_enrollment_registry(Some(&fresh), Some(&KEY), false)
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
        .configure_enrollment_registry(Some(&fresh), Some(&KEY), false)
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
        restored
            .authenticate_worker(ORIGIN, &existing)
            .await
            .unwrap(),
        None
    );
    let second = [91; 32];
    restored
        .configure_enrollment_registry(Some(&second), Some(&KEY), true)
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
        .configure_enrollment_registry(Some(&second), Some(&KEY), false)
        .await
        .unwrap();
    let third = [92; 32];
    reopened
        .configure_enrollment_registry(Some(&third), Some(&KEY), true)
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
        .configure_enrollment_registry(Some(&OPERATOR), Some(&KEY), false)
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
    let database = crate::PostgresDatabase::create().await.unwrap();
    check_registry(database.url()).await;
}
