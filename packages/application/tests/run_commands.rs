use std::sync::Arc;

use azami_application::{
    DeliveryCommand, DeliveryReceiptError, InitialSeating, RunAuthorizationError, RunCommand,
    RunCommandError, RunLifecycle, RunPrincipal, SeatingCommand,
};
use azami_formation::{
    Assignment, AssignmentId, DeliveryDeferralReason, DeliveryId, FormationDefinition, MemberId,
    ReportId, ReportKind, RoleId, RunEvent, RunId, RunStart, RunTransition, SeatBinding,
    SeatingActor, SeatingChange, TransitionError,
};
use azami_storage::{LedgerActor, LedgerError, MigrationMode, NewLedgerEvent, Storage};

struct Fixture {
    storage: Arc<Storage>,
    lifecycle: RunLifecycle,
    run: RunId,
    leader: RunPrincipal,
    assignee: RunPrincipal,
    stale_leader: RunPrincipal,
    initial_event_count: usize,
}

async fn seated_run() -> Fixture {
    seated_run_in("sqlite://:memory:").await
}

async fn seated_run_in(database: &str) -> Fixture {
    let storage = Arc::new(Storage::connect(database).await.unwrap());
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap().unwrap();
    let lifecycle = RunLifecycle::new(Arc::clone(&storage));
    let run = RunId("run".into());
    let leader = MemberId("leader".into());
    let worker = MemberId("worker".into());
    let seats = ["leader", "worker"].map(|name| SeatBinding {
        node_id: "node".into(),
        pane_id: format!("pane-{name}"),
        session_id: format!("session-{name}"),
    });
    let [lead_binding, worker_binding] = seats;
    let coordinator = RoleId("coordinator".into());
    let contributor = RoleId("contributor".into());
    let operator = SeatingActor::Operator {
        operator_id: "operator".into(),
    };
    let first = lifecycle.start_with_seating(
        &SeatingCommand { run: &run, actor: &operator, command_id: "start", occurred_at: 1 },
        InitialSeating {
            start: RunStart {
                definition: FormationDefinition::from_toml(
                    "version = 1\nid = 'team'\ncoordinator = 'coordinator'\n[[roles]]\nid = 'coordinator'\n[[roles]]\nid = 'contributor'\n",
                ).unwrap(),
                definition_digest: "fixture-digest".into(),
                azami_version: "0.0.2".into(),
                policy_version: "1".into(),
            },
            operator_id: "operator".into(),
            communication_tag: None,
            source_run: None,
            seats: vec![
                SeatingChange::Add { role: coordinator.clone(), member: leader.clone(), binding: lead_binding.clone() },
                SeatingChange::Add { role: contributor.clone(), member: worker.clone(), binding: worker_binding.clone() },
            ],
        },
        |_| true,
    ).await.unwrap();
    let principal = |member: &MemberId, role: &RoleId, binding: SeatBinding| RunPrincipal::Member {
        run: run.clone(),
        member: member.clone(),
        role: role.clone(),
        binding,
    };
    let lead = principal(&leader, &coordinator, lead_binding.clone());
    let worker_principal = principal(&worker, &contributor, worker_binding.clone());
    let stale_lead = principal(
        &leader,
        &coordinator,
        SeatBinding {
            session_id: "previous-session".into(),
            ..lead_binding
        },
    );
    Fixture {
        storage,
        lifecycle,
        run,
        leader: lead,
        assignee: worker_principal,
        stale_leader: stale_lead,
        initial_event_count: first.sequences.len(),
    }
}

#[tokio::test]
async fn assignment_dispatch_and_deferral_replay_as_one_command() {
    let fixture = seated_run().await;
    let assignment = |id: &str| Assignment {
        id: AssignmentId(id.into()),
        member: MemberId("worker".into()),
        summary: "Check the example".into(),
        touching: vec![],
        acceptance: vec!["The example runs".into()],
    };
    let command = |id| RunCommand {
        run: &fixture.run,
        command_id: id,
        occurred_at: 2,
    };
    fixture
        .lifecycle
        .assign(
            &command("offer-deferred:assign"),
            &fixture.leader,
            assignment("prior"),
        )
        .await
        .unwrap();
    let issued = fixture
        .lifecycle
        .assign_with_delivery(
            &command("assign"),
            &fixture.leader,
            assignment("task"),
            |_| Err(DeliveryDeferralReason::WorkerUnavailable),
        )
        .await
        .unwrap();
    assert_eq!(issued.sequences.len(), 3);
    let rows = fixture.storage.read_run_events(&fixture.run).await.unwrap();
    let events = &rows[rows.len() - 3..];
    assert!(
        events
            .iter()
            .all(|row| row.entry.command_id.as_deref() == Some("assign"))
    );
    assert!(matches!(
        &events[2].entry.event.transition,
        RunTransition::DeferDelivery { delivery, generation: None, reason: DeliveryDeferralReason::WorkerUnavailable }
            if delivery.0 == "delivery:assign"
    ));

    let replayed = fixture
        .lifecycle
        .assign_with_delivery(
            &command("assign"),
            &fixture.leader,
            assignment("task"),
            |_| panic!("must not reserve again"),
        )
        .await
        .unwrap();
    assert_eq!(replayed, issued);

    let changed = Assignment {
        member: MemberId("absent".into()),
        ..assignment("task")
    };
    assert!(matches!(
        fixture
            .lifecycle
            .assign_with_delivery(
                &command("new"),
                &fixture.leader,
                changed.clone(),
                |_| panic!("must not reserve an absent seat"),
            )
            .await,
        Err(RunCommandError::Authorization(
            RunAuthorizationError::Denied
        ))
    ));
    assert!(matches!(
        fixture
            .lifecycle
            .assign_with_delivery(&command("assign"), &fixture.leader, changed, |_| panic!(
                "must not reserve conflicting input"
            ),)
            .await,
        Err(RunCommandError::Ledger(LedgerError::CommandConflict))
    ));
}

#[tokio::test]
async fn only_the_reserved_worker_generation_can_defer_an_offer() {
    let fixture = seated_run().await;
    let assignment = Assignment {
        id: AssignmentId("task".into()),
        member: MemberId("worker".into()),
        summary: "Check the example".into(),
        touching: vec![],
        acceptance: vec!["The example runs".into()],
    };
    let assign = RunCommand {
        run: &fixture.run,
        command_id: "assign",
        occurred_at: 2,
    };
    fixture
        .lifecycle
        .assign_with_delivery(&assign, &fixture.leader, assignment, |binding| {
            assert_eq!(binding.pane_id, "pane-worker");
            assert_eq!(binding.session_id, "session-worker");
            Ok("first-generation".into())
        })
        .await
        .unwrap();

    let status = fixture
        .lifecycle
        .read_status(&RunPrincipal::deployment_operator(), &fixture.run)
        .await
        .unwrap();
    assert_eq!(status.pending_deliveries, 1);
    assert_eq!(
        status.latest_pending_delivery.unwrap().delivery.0,
        "delivery:assign"
    );
    let inbox = fixture
        .lifecycle
        .read_inbox(&fixture.leader, &fixture.run, &MemberId("leader".into()), 0)
        .await
        .unwrap();
    assert_eq!(inbox.entries.len(), 1);
    assert_eq!(
        inbox.entries[0].kind,
        azami_application::InboxKind::DeliveryPending
    );

    // A caller already used this request ID for unrelated work.
    let colliding_command = RunCommand {
        run: &fixture.run,
        command_id: "defer",
        occurred_at: 3,
    };
    fixture
        .lifecycle
        .assign(
            &colliding_command,
            &fixture.leader,
            Assignment {
                id: AssignmentId("another-task".into()),
                member: MemberId("worker".into()),
                summary: "Check the other example".into(),
                touching: vec![],
                acceptance: vec!["The other example runs".into()],
            },
        )
        .await
        .unwrap();

    let delivery = DeliveryId("delivery:assign".into());
    let command = DeliveryCommand {
        delivery: &delivery,
        command_id: "defer",
        occurred_at: 3,
    };
    let reason = DeliveryDeferralReason::NoEligibleNativeRoute;
    assert!(matches!(
        fixture
            .lifecycle
            .defer_delivery("node", &command, "next-generation", reason)
            .await,
        Err(DeliveryReceiptError::Ledger(
            LedgerError::DeliveryTransition(TransitionError::DeliveryOfferGenerationMismatch)
        ))
    ));
    let first = fixture
        .lifecycle
        .defer_delivery("node", &command, "first-generation", reason)
        .await
        .unwrap();
    assert_eq!(
        fixture
            .lifecycle
            .defer_delivery("node", &command, "first-generation", reason)
            .await
            .unwrap(),
        first
    );
    assert_eq!(
        fixture
            .lifecycle
            .defer_delivery("node", &command, "next-generation", reason)
            .await
            .unwrap(),
        first
    );
    assert_eq!(first, "worker-delivery-deferral:delivery:assign");
    let rows = fixture.storage.read_run_events(&fixture.run).await.unwrap();
    assert_eq!(
        rows.iter()
            .filter(|row| row.entry.event_id == first)
            .count(),
        1
    );
    assert!(
        rows.iter()
            .find(|row| row.entry.event_id == first)
            .unwrap()
            .entry
            .command_id
            .is_none()
    );
    let status = fixture
        .lifecycle
        .read_status(&RunPrincipal::deployment_operator(), &fixture.run)
        .await
        .unwrap();
    assert_eq!(status.pending_deliveries, 0);
    assert_eq!(status.deferred_deliveries, 1);
}

#[tokio::test]
async fn assigns_and_reports_only_for_the_authorized_current_member() {
    let Fixture {
        storage,
        lifecycle,
        run,
        leader,
        assignee,
        stale_leader,
        initial_event_count,
    } = seated_run().await;
    let RunPrincipal::Member {
        member, binding, ..
    } = &assignee
    else {
        panic!("the assignee is a Member");
    };
    let assign = RunCommand {
        run: &run,
        command_id: "assign",
        occurred_at: 2,
    };
    let assignment = Assignment {
        id: AssignmentId("task".into()),
        member: member.clone(),
        summary: "Check the example".into(),
        touching: vec![],
        acceptance: vec!["The example runs".into()],
    };
    for caller in [&assignee, &stale_leader, &RunPrincipal::Worker] {
        assert!(matches!(
            lifecycle.assign(&assign, caller, assignment.clone()).await,
            Err(RunCommandError::Authorization(
                RunAuthorizationError::Denied
            ))
        ));
    }
    assert_eq!(
        storage.read_run_events(&run).await.unwrap().len(),
        initial_event_count
    );

    let assigned = lifecycle
        .assign(&assign, &leader, assignment.clone())
        .await
        .unwrap();
    assert_eq!(
        lifecycle
            .assign(&assign, &leader, assignment.clone())
            .await
            .unwrap(),
        assigned,
    );

    let close = RunCommand {
        run: &run,
        command_id: "close",
        occurred_at: 5,
    };
    let operator = RunPrincipal::deployment_operator();
    for caller in [&assignee, &stale_leader, &operator, &RunPrincipal::Worker] {
        assert!(matches!(
            lifecycle
                .close_assignment(&close, caller, &assignment.id)
                .await,
            Err(RunCommandError::Authorization(
                RunAuthorizationError::Denied
            ))
        ));
    }
    let other_run = RunId("other-run".into());
    let wrong_run = RunCommand {
        run: &other_run,
        ..close
    };
    assert!(matches!(
        lifecycle
            .close_assignment(&wrong_run, &leader, &assignment.id)
            .await,
        Err(RunCommandError::Authorization(
            RunAuthorizationError::Denied
        ))
    ));
    assert!(matches!(
        lifecycle
            .close_assignment(&close, &leader, &assignment.id)
            .await,
        Err(RunCommandError::Ledger(LedgerError::AssignmentClosure(
            azami_formation::TransitionError::ResultRequired
        )))
    ));
    lifecycle
        .report(
            &RunCommand {
                command_id: "progress",
                occurred_at: 3,
                run: &run,
            },
            &assignee,
            &assignment.id,
            ReportId("progress".into()),
            ReportKind::Progress,
        )
        .await
        .unwrap();
    assert!(matches!(
        lifecycle
            .close_assignment(&close, &leader, &assignment.id)
            .await,
        Err(RunCommandError::Ledger(LedgerError::AssignmentClosure(
            azami_formation::TransitionError::ResultRequired
        )))
    ));

    let report = RunCommand {
        run: &run,
        command_id: "report",
        occurred_at: 3,
    };
    let report_id = ReportId("result".into());
    assert!(matches!(
        lifecycle
            .report(
                &report,
                &leader,
                &assignment.id,
                report_id.clone(),
                ReportKind::Result
            )
            .await,
        Err(RunCommandError::Authorization(
            RunAuthorizationError::Denied
        ))
    ));
    let reported = lifecycle
        .report(
            &report,
            &assignee,
            &assignment.id,
            report_id.clone(),
            ReportKind::Result,
        )
        .await
        .unwrap();
    assert_eq!(
        lifecycle
            .report(
                &report,
                &assignee,
                &assignment.id,
                report_id.clone(),
                ReportKind::Result
            )
            .await
            .unwrap(),
        reported,
    );
    let end = RunCommand {
        run: &run,
        command_id: "end",
        occurred_at: 4,
    };
    assert!(matches!(
        lifecycle.end(&end, &leader).await,
        Err(RunCommandError::Ledger(LedgerError::RunHasOpenAssignments))
    ));
    let events = storage.read_run_events(&run).await.unwrap();
    assert_eq!(events.len(), initial_event_count + 3);
    let recorded = events.last().unwrap();
    assert_eq!(recorded.entry.actor.member, Some(member.clone()));
    assert_eq!(
        recorded.entry.actor.session_id.as_deref(),
        Some(binding.session_id.as_str())
    );

    let settled = lifecycle
        .close_assignment(&close, &leader, &assignment.id)
        .await
        .unwrap();
    assert!(
        settled
            .projection
            .assignment(&assignment.id)
            .unwrap()
            .is_closed()
    );
    let retry = RunCommand {
        occurred_at: 6,
        ..close
    };
    assert_eq!(
        lifecycle
            .close_assignment(&retry, &leader, &assignment.id)
            .await
            .unwrap(),
        settled
    );
    assert!(matches!(
        lifecycle
            .close_assignment(&retry, &assignee, &assignment.id)
            .await,
        Err(RunCommandError::Authorization(
            RunAuthorizationError::Denied
        ))
    ));
    assert!(matches!(
        lifecycle
            .close_assignment(&retry, &leader, &AssignmentId("different".into()))
            .await,
        Err(RunCommandError::Ledger(LedgerError::CommandConflict))
    ));
    let new_close = RunCommand {
        command_id: "new-close",
        ..retry
    };
    let rejected = lifecycle
        .close_assignment(&new_close, &leader, &assignment.id)
        .await;
    assert!(
        matches!(
            rejected,
            Err(RunCommandError::Ledger(LedgerError::AssignmentClosure(
                TransitionError::AssignmentClosed
            )))
        ),
        "expected the already-closed rejection after a command ID conflict, got {rejected:?}"
    );
    let settled_history = storage.read_run_events(&run).await.unwrap();
    assert_eq!(settled_history.len(), events.len() + 1);
    let RunPrincipal::Member {
        binding: stale_binding,
        ..
    } = &stale_leader
    else {
        panic!("the coordinator is a Member");
    };
    assert!(matches!(
        storage
            .append_bound_member_command(&settled_history.last().unwrap().entry, stale_binding)
            .await,
        Err(LedgerError::SeatBindingChanged)
    ));

    lifecycle.end(&end, &leader).await.unwrap();
    for command in [&retry, &new_close] {
        assert!(matches!(
            lifecycle
                .close_assignment(command, &leader, &assignment.id)
                .await,
            Err(RunCommandError::Authorization(
                RunAuthorizationError::RunEnded
            ))
        ));
    }
    let ended_history = storage.read_run_events(&run).await.unwrap();
    let assign_retry = lifecycle.assign(&assign, &leader, assignment.clone()).await;
    let report_retry = lifecycle
        .report(
            &report,
            &assignee,
            &assignment.id,
            report_id.clone(),
            ReportKind::Result,
        )
        .await;
    assert!(
        assign_retry
            .as_ref()
            .is_ok_and(|result| result == &assigned)
            && report_retry
                .as_ref()
                .is_ok_and(|result| result == &reported),
        "assign retry: {assign_retry:?}, report retry: {report_retry:?}"
    );
    let changed_report = lifecycle
        .report(
            &report,
            &assignee,
            &assignment.id,
            ReportId("different-result".into()),
            ReportKind::Result,
        )
        .await;
    assert!(matches!(
        changed_report,
        Err(RunCommandError::Ledger(LedgerError::CommandConflict))
    ));
    let new_assign = RunCommand {
        command_id: "new-assign",
        ..assign
    };
    assert!(matches!(
        lifecycle.assign(&new_assign, &leader, assignment).await,
        Err(RunCommandError::Authorization(
            RunAuthorizationError::RunEnded
        ))
    ));
    assert_eq!(storage.read_run_events(&run).await.unwrap(), ended_history);
}

#[tokio::test]
async fn ends_only_for_the_authorized_caller_and_replays_the_committed_end() {
    let Fixture {
        storage,
        lifecycle,
        run,
        leader,
        assignee,
        stale_leader,
        initial_event_count,
    } = seated_run().await;
    let end = RunCommand {
        run: &run,
        command_id: "end",
        occurred_at: 3,
    };
    let operator = RunPrincipal::deployment_operator();
    for caller in [&RunPrincipal::Worker, &assignee, &stale_leader] {
        assert!(matches!(
            lifecycle.end(&end, caller).await,
            Err(RunCommandError::Authorization(
                RunAuthorizationError::Denied
            ))
        ));
    }
    let result = lifecycle.end(&end, &operator).await.unwrap();
    assert!(result.projection.is_ended());
    assert_eq!(lifecycle.end(&end, &operator).await.unwrap(), result);
    assert!(matches!(
        lifecycle.end(&end, &leader).await,
        Err(RunCommandError::Ledger(LedgerError::CommandConflict))
    ));
    let other = RunCommand {
        command_id: "different-end",
        ..end
    };
    assert!(matches!(
        lifecycle.end(&other, &operator).await,
        Err(RunCommandError::Authorization(
            RunAuthorizationError::RunEnded
        ))
    ));
    let events = storage.read_run_events(&run).await.unwrap();
    assert_eq!(events.len(), initial_event_count + 1);
    assert_eq!(
        events.last().unwrap().seating_actor,
        Some(SeatingActor::Operator {
            operator_id: "operator".into(),
        })
    );
}

#[tokio::test]
async fn records_the_verified_coordinator_as_the_end_actor() {
    let Fixture {
        storage,
        lifecycle,
        run,
        leader,
        stale_leader,
        ..
    } = seated_run().await;
    let RunPrincipal::Member {
        member,
        role,
        binding,
        ..
    } = &leader
    else {
        panic!("the coordinator is a Member");
    };
    let end = RunCommand {
        run: &run,
        command_id: "end",
        occurred_at: 2,
    };
    let result = lifecycle.end(&end, &leader).await.unwrap();
    assert_eq!(lifecycle.end(&end, &leader).await.unwrap(), result);
    assert!(matches!(
        lifecycle.end(&end, &stale_leader).await,
        Err(RunCommandError::Authorization(
            RunAuthorizationError::Denied
        ))
    ));
    assert_eq!(
        storage
            .read_run_events(&run)
            .await
            .unwrap()
            .last()
            .unwrap()
            .seating_actor,
        Some(SeatingActor::Member {
            member: member.clone(),
            role: role.clone(),
            session_id: binding.session_id.clone(),
        })
    );
}

#[tokio::test]
async fn receipts_replay_once_and_keep_hook_proof_separate_from_pane_handoff() {
    use azami_application::{DeliveryCommand, DeliveryReceiptError, DeliveryReceiptEvidence};
    use azami_formation::{
        DeliveryHookEvidence, DeliveryId, DeliveryReceiptStage, TransitionError,
    };

    // Exercise concurrent writers with the same file-backed SQLite mode as
    // the server. Shared-cache in-memory databases can return SQLITE_LOCKED
    // instead of waiting for a writer to commit.
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("receipts.sqlite");
    let f = seated_run_in(&format!("sqlite://{}?mode=rwc", path.display())).await;
    let RunPrincipal::Member {
        member, binding, ..
    } = &f.assignee
    else {
        panic!("the assignee is a Member");
    };
    let assignment = Assignment {
        id: AssignmentId("task".into()),
        member: member.clone(),
        summary: "Check the example".into(),
        touching: vec![],
        acceptance: vec!["The example runs".into()],
    };
    f.lifecycle
        .assign(
            &RunCommand {
                run: &f.run,
                command_id: "assign",
                occurred_at: 2,
            },
            &f.leader,
            assignment.clone(),
        )
        .await
        .unwrap();
    let delivery = DeliveryId("delivery".into());
    f.storage
        .append_run_command(&[NewLedgerEvent {
            event_id: delivery.0.clone(),
            occurred_at: 3,
            source_at: None,
            actor: LedgerActor::default(),
            node_id: Some(binding.node_id.clone()),
            command_id: Some("register-delivery".into()),
            causation_id: None,
            event: RunEvent {
                run: f.run.clone(),
                transition: RunTransition::RegisterDelivery {
                    delivery: delivery.clone(),
                    assignment: assignment.id,
                    destination: binding.clone(),
                },
            },
        }])
        .await
        .unwrap();
    let hook = DeliveryHookEvidence {
        session_id: binding.session_id.clone(),
        token_digest: [7; 32],
    };
    let receipt = |occurred_at| DeliveryCommand {
        command_id: "turn-evidence",
        delivery: &delivery,
        occurred_at,
    };
    let node = &binding.node_id;
    let evidence = || DeliveryReceiptEvidence::AgentHook(hook.clone());
    assert!(matches!(
        f.lifecycle
            .record_delivery_receipt("another-node", &receipt(4), None, evidence())
            .await,
        Err(DeliveryReceiptError::UnknownDelivery)
    ));
    assert!(matches!(
        f.lifecycle
            .record_delivery_receipt(node, &receipt(4), None, evidence())
            .await,
        Err(DeliveryReceiptError::Ledger(
            LedgerError::DeliveryTransition(TransitionError::InvalidReceiptEvidence,)
        ))
    ));
    let bind = DeliveryCommand {
        command_id: "bind",
        delivery: &delivery,
        occurred_at: 5,
    };
    let bound = f
        .lifecycle
        .bind_delivery_session(node, &bind, hook.clone())
        .await
        .unwrap();
    assert_eq!(
        f.lifecycle
            .bind_delivery_session(node, &bind, hook.clone())
            .await
            .unwrap(),
        bound
    );
    let wrong_session = DeliveryReceiptEvidence::AgentHook(DeliveryHookEvidence {
        session_id: "another-session".into(),
        ..hook.clone()
    });
    assert!(matches!(
        f.lifecycle
            .record_delivery_receipt(node, &receipt(6), None, wrong_session)
            .await,
        Err(DeliveryReceiptError::Ledger(
            LedgerError::DeliveryTransition(TransitionError::InvalidReceiptEvidence,)
        ))
    ));
    let first_command = receipt(7);
    let retry_command = receipt(7);
    let (first, retry) = tokio::join!(
        f.lifecycle
            .record_delivery_receipt(node, &first_command, Some(6), evidence()),
        f.lifecycle
            .record_delivery_receipt(node, &retry_command, Some(6), evidence()),
    );
    let event_id = first.unwrap();
    assert_eq!(retry.unwrap(), event_id);
    assert_eq!(
        f.lifecycle
            .record_delivery_receipt(node, &receipt(8), Some(6), evidence())
            .await
            .unwrap(),
        event_id,
    );
    let wrong_digest = DeliveryReceiptEvidence::AgentHook(DeliveryHookEvidence {
        token_digest: [8; 32],
        ..hook
    });
    assert!(matches!(
        f.lifecycle
            .record_delivery_receipt(node, &receipt(8), Some(6), wrong_digest)
            .await,
        Err(DeliveryReceiptError::Ledger(LedgerError::CommandConflict))
    ));
    let replayed = f.lifecycle.load_run(&f.run).await.unwrap().unwrap();
    let [record] = replayed.delivery_receipts(&delivery) else {
        panic!("only the hook receipt was recorded");
    };
    assert_eq!(record.stage, DeliveryReceiptStage::TurnStarted);
    assert_eq!(record.event_id, event_id);
    assert_eq!(record.occurred_at, 7);
    assert_eq!(record.source_at, Some(6));
    let pane = DeliveryCommand {
        command_id: "pane-evidence",
        delivery: &delivery,
        occurred_at: 9,
    };
    f.lifecycle
        .record_delivery_receipt(node, &pane, None, DeliveryReceiptEvidence::PaneHandoff)
        .await
        .unwrap();
    let replayed = f.lifecycle.load_run(&f.run).await.unwrap().unwrap();
    assert_eq!(
        replayed
            .delivery_receipts(&delivery)
            .iter()
            .map(|receipt| receipt.stage)
            .collect::<Vec<_>>(),
        [
            DeliveryReceiptStage::TurnStarted,
            DeliveryReceiptStage::Received
        ],
    );
}
