use std::sync::Arc;

use azami_application::{
    DeliveryCommand, DeliveryReceiptError, DeliveryReceiptEvidence, InitialSeating, LoadRunError,
    ReadRunError, RunAuthorizationError, RunCommand, RunCommandError, RunLifecycle, RunPrincipal,
    SeatingCommand,
};
use azami_formation::{
    Assignment, AssignmentId, DeliveryDeferralReason, DeliveryId, DeliveryInputBinding,
    FormationDefinition, MemberId, ReportId, ReportKind, RoleId, RunEvent, RunId, RunStart,
    RunTransition, SeatBinding, SeatingActor, SeatingChange, TransitionError,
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
    let _reader = storage.register_ledger_reader().await.unwrap();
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
async fn fenced_assignment_retry_replaces_an_unadmitted_offer_once() {
    async fn assert_pending_notice(f: &Fixture) {
        let status = f
            .lifecycle
            .read_status(&RunPrincipal::deployment_operator(), &f.run)
            .await
            .unwrap();
        assert_eq!(status.pending_deliveries, 1);
        let pending = status.latest_pending_delivery.unwrap();
        assert_eq!(pending.delivery.0, "delivery:assign");
        assert_eq!(pending.assignment.0, "task");

        let inbox = f
            .lifecycle
            .read_inbox(&f.leader, &f.run, &MemberId("leader".into()), 0)
            .await
            .unwrap();
        assert_eq!(inbox.entries.len(), 1);
        assert_eq!(
            inbox.entries[0].kind,
            azami_application::InboxKind::DeliveryPending
        );
        assert_eq!(
            inbox.entries[0].pending_delivery.as_ref().unwrap().delivery,
            pending.delivery
        );
    }

    let f = seated_run().await;
    let assignment = Assignment {
        id: AssignmentId("task".into()),
        member: MemberId("worker".into()),
        summary: "Check the fixture".into(),
        touching: vec![],
        acceptance: vec!["Finish".into()],
    };
    let command = RunCommand {
        run: &f.run,
        command_id: "assign",
        occurred_at: 2,
    };
    let issued = f
        .lifecycle
        .assign_with_fenced_delivery(&command, &f.leader, assignment.clone(), |_, old| {
            assert_eq!(old, None);
            Ok(("old".into(), true))
        })
        .await
        .unwrap();
    assert_pending_notice(&f).await;

    let replay = f
        .lifecycle
        .assign_with_fenced_delivery(&command, &f.leader, assignment.clone(), |_, old| {
            assert_eq!(old, Some("old"));
            Ok(("new".into(), true))
        })
        .await
        .unwrap();
    assert_eq!(replay.sequences, issued.sequences);
    assert_pending_notice(&f).await;

    f.lifecycle
        .assign_with_fenced_delivery(&command, &f.leader, assignment, |_, old| {
            assert_eq!(old, Some("new"));
            Err(DeliveryDeferralReason::WorkerUnavailable)
        })
        .await
        .unwrap();
    let rows = f.storage.read_run_events(&f.run).await.unwrap();
    assert_eq!(
        rows.iter()
            .filter(|row| matches!(
                &row.entry.event.transition,
                RunTransition::ReserveFencedDeliveryOffer {
                    previous_generation: Some(_),
                    ..
                }
            ))
            .count(),
        1,
    );
}

#[tokio::test]
async fn cancellation_reads_respect_assignment_ownership_and_inbox_cursors() {
    let f = seated_run().await;
    let operator = RunPrincipal::deployment_operator();
    let member = MemberId("worker".into());

    for (id, recipient, reason) in [
        ("worker-task", "worker", "Work withdrawn"),
        ("lead-task", "leader", "Coordinator-only work withdrawn"),
    ] {
        let assignment = AssignmentId(id.into());
        let assigned = f
            .lifecycle
            .assign_with_delivery(
                &RunCommand {
                    run: &f.run,
                    command_id: id,
                    occurred_at: 2,
                },
                &f.leader,
                Assignment {
                    id: assignment.clone(),
                    member: MemberId(recipient.into()),
                    summary: "Check the fixture".into(),
                    touching: vec![],
                    acceptance: vec!["Finish".into()],
                },
                |_| Ok("original".into()),
            )
            .await
            .unwrap();
        f.lifecycle
            .cancel_assignment(
                &RunCommand {
                    run: &f.run,
                    command_id: &format!("cancel-{id}"),
                    occurred_at: 3,
                },
                &f.leader,
                assignment,
                reason.into(),
            )
            .await
            .unwrap();
        let after = *assigned.sequences.last().unwrap();
        if recipient == "worker" {
            let page = f
                .lifecycle
                .read_inbox(&f.assignee, &f.run, &member, after)
                .await
                .unwrap();
            assert_eq!(page.entries.len(), 1);
            assert_eq!(
                page.entries[0].kind,
                azami_application::InboxKind::AssignmentCanceled
            );
            assert_eq!(
                page.entries[0]
                    .assignment_cancellation
                    .as_ref()
                    .unwrap()
                    .reason,
                reason
            );
        }
    }

    for (principal, count, expected) in [
        (&operator, 2, "lead-task"),
        (&f.leader, 2, "lead-task"),
        (&f.assignee, 1, "worker-task"),
    ] {
        let status = f.lifecycle.read_status(principal, &f.run).await.unwrap();
        assert_eq!(status.canceled_assignments, count);
        assert_eq!(
            status.latest_assignment_cancellation.unwrap().assignment.0,
            expected
        );
    }
    let inbox = f
        .lifecycle
        .read_inbox(&f.assignee, &f.run, &member, 0)
        .await
        .unwrap();
    assert_eq!(inbox.entries.len(), 2);
    assert_eq!(
        inbox.entries[0].kind,
        azami_application::InboxKind::AssignmentIssued
    );
    assert_eq!(
        inbox.entries[0]
            .assignment_cancellation
            .as_ref()
            .unwrap()
            .reason,
        "Work withdrawn"
    );
    assert_eq!(
        inbox.entries[1].kind,
        azami_application::InboxKind::AssignmentCanceled
    );

    let coordinator_inbox = f
        .lifecycle
        .read_inbox(&f.leader, &f.run, &MemberId("leader".into()), 0)
        .await
        .unwrap();
    let cancellations: Vec<_> = coordinator_inbox
        .entries
        .iter()
        .filter(|entry| entry.kind == azami_application::InboxKind::AssignmentCanceled)
        .map(|entry| {
            let notice = entry.assignment_cancellation.as_ref().unwrap();
            (notice.assignment.0.as_str(), notice.reason.as_str())
        })
        .collect();
    assert_eq!(
        cancellations,
        [
            ("worker-task", "Work withdrawn"),
            ("lead-task", "Coordinator-only work withdrawn"),
        ]
    );
}

#[tokio::test]
async fn cancellation_after_handover_is_visible_to_the_successor() {
    let f = seated_run().await;
    let task = AssignmentId("transferred-task".into());
    let recipient = MemberId("worker".into());
    let successor = MemberId("successor".into());
    let role = RoleId("contributor".into());
    let binding = SeatBinding {
        node_id: "node".into(),
        pane_id: "successor-pane".into(),
        session_id: "successor-session".into(),
    };
    let command = |command_id, occurred_at| RunCommand {
        run: &f.run,
        command_id,
        occurred_at,
    };
    let issued = f
        .lifecycle
        .assign_with_delivery(
            &command("issue-transfer", 2),
            &f.leader,
            Assignment {
                id: task.clone(),
                member: recipient.clone(),
                summary: "Review the example".into(),
                touching: vec![],
                acceptance: vec!["Record findings".into()],
            },
            |_| Ok("generation".into()),
        )
        .await
        .unwrap();
    let transfer = [SeatingChange::Transfer {
        role: role.clone(),
        outgoing: recipient.clone(),
        successor: successor.clone(),
        binding: binding.clone(),
        assignments: vec![task.clone()],
    }];
    let handed_over = f
        .lifecycle
        .seat(
            &command("transfer", 3),
            &f.leader,
            &issued.projection.seating_revision(&transfer),
            &transfer,
            None,
            |_| true,
        )
        .await
        .unwrap();
    let reason = "The example was withdrawn";
    f.lifecycle
        .cancel_assignment(
            &command("cancel-transfer", 4),
            &f.leader,
            task.clone(),
            reason.into(),
        )
        .await
        .unwrap();

    let principal = RunPrincipal::Member {
        run: f.run.clone(),
        member: successor.clone(),
        role,
        binding,
    };
    let inbox = f
        .lifecycle
        .read_inbox(&principal, &f.run, &successor, 0)
        .await
        .unwrap();
    assert_eq!(inbox.entries.len(), 2);
    for (entry, kind) in inbox.entries.iter().zip([
        azami_application::InboxKind::AssignmentHandedOver,
        azami_application::InboxKind::AssignmentCanceled,
    ]) {
        assert_eq!(entry.kind, kind);
        assert_eq!(entry.assignment, task);
        assert_eq!(
            entry.assignment_cancellation.as_ref().unwrap().reason,
            reason
        );
    }
    let after = *handed_over.sequences.last().unwrap();
    let update = f
        .lifecycle
        .read_inbox(&principal, &f.run, &successor, after)
        .await
        .unwrap();
    assert_eq!(update.entries, inbox.entries[1..]);
    let former_recipient = f
        .lifecycle
        .read_inbox(&f.assignee, &f.run, &recipient, 0)
        .await;
    assert!(
        matches!(
            former_recipient,
            Err(ReadRunError::Load(LoadRunError::Authorization(
                RunAuthorizationError::Denied
            )))
        ),
        "{former_recipient:?}",
    );
}

#[tokio::test]
async fn legacy_reservation_replays_without_reoffering() {
    let f = seated_run().await;
    let assignment = Assignment {
        id: AssignmentId("task".into()),
        member: MemberId("worker".into()),
        summary: "Check the fixture".into(),
        touching: vec![],
        acceptance: vec!["Finish".into()],
    };
    let command = RunCommand {
        run: &f.run,
        command_id: "legacy-assign",
        occurred_at: 2,
    };
    let original = f
        .lifecycle
        .assign_with_delivery(
            &command,
            &f.leader,
            assignment.clone(),
            |_| Ok("old".into()),
        )
        .await
        .unwrap();
    let replay = f
        .lifecycle
        .assign_with_fenced_delivery(&command, &f.leader, assignment, |_, _| {
            panic!("a legacy reservation cannot prove that input was fenced")
        })
        .await
        .unwrap();
    assert_eq!(replay.sequences, original.sequences);
    let rows = f.storage.read_run_events(&f.run).await.unwrap();
    assert!(rows.iter().any(|row| matches!(
        row.entry.event.transition,
        RunTransition::ReserveDeliveryOffer { .. }
    )));
    assert!(!rows.iter().any(|row| matches!(
        row.entry.event.transition,
        RunTransition::ReserveFencedDeliveryOffer { .. }
    )));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn fenced_reoffer_and_old_admission_are_serialized_in_both_orders() {
    use azami_formation::DeliveryHookEvidence;
    use std::{
        future::{Future, poll_fn},
        pin::Pin,
        sync::mpsc,
        task::Poll,
        time::Duration,
    };
    use tokio::sync::oneshot;

    async fn poll_while_writer_is_held<T>(mut future: Pin<&mut impl Future<Output = T>>) {
        poll_fn(|cx| {
            assert!(future.as_mut().poll(cx).is_pending());
            Poll::Ready(())
        })
        .await;
    }

    for admission_first in [true, false] {
        let directory = tempfile::tempdir().unwrap();
        let f = seated_run_in(&format!(
            "sqlite://{}?mode=rwc",
            directory.path().join("ledger.db").display()
        ))
        .await;
        let assignment = Assignment {
            id: AssignmentId("task".into()),
            member: MemberId("worker".into()),
            summary: "Check the fixture".into(),
            touching: vec![],
            acceptance: vec!["Finish".into()],
        };
        let command = RunCommand {
            run: &f.run,
            command_id: "race-assign",
            occurred_at: 2,
        };
        f.lifecycle
            .assign_with_fenced_delivery(&command, &f.leader, assignment, |_, previous| {
                assert_eq!(previous, None);
                Ok(("old".into(), true))
            })
            .await
            .unwrap();
        let delivery = DeliveryId("delivery:race-assign".into());
        let bind_command = DeliveryCommand {
            command_id: "race-bind-old",
            delivery: &delivery,
            occurred_at: 3,
        };
        let evidence = DeliveryHookEvidence {
            session_id: "session-worker".into(),
            token_digest: [7; 32],
        };
        let bind = f
            .lifecycle
            .bind_delivery_session_for_offer(
                "node",
                &bind_command,
                evidence.clone(),
                Some("raw-worker".into()),
                Some("old"),
                || Ok(()),
            )
            .await
            .unwrap();
        let original = f
            .storage
            .read_run_events(&f.run)
            .await
            .unwrap()
            .into_iter()
            .find(|row| row.entry.command_id.as_deref() == Some("race-assign"))
            .unwrap()
            .entry;
        let RunPrincipal::Member {
            binding: caller, ..
        } = &f.leader
        else {
            unreachable!();
        };
        let (entered, locked) = oneshot::channel();
        let (release, resume) = mpsc::channel();
        let storage = Arc::clone(&f.storage);
        if admission_first {
            let delivery = delivery.clone();
            let admitted = tokio::spawn(async move {
                storage
                    .append_delivery_input_admission(
                        &delivery,
                        "node",
                        DeliveryInputBinding {
                            generation: "old",
                            expected_session_id: "session-worker",
                            bind_event_id: &bind,
                        },
                        (1000, 1000),
                        move || {
                            entered.send(()).unwrap();
                            resume.recv_timeout(Duration::from_secs(5)).unwrap();
                            Ok(())
                        },
                    )
                    .await
            });
            locked.await.unwrap();
            let mut reoffer = Box::pin(f.storage.append_assignment_fenced_delivery(
                &original,
                caller,
                |_, _| panic!("a committed admission must prevent reservation"),
            ));
            poll_while_writer_is_held(reoffer.as_mut()).await;
            release.send(()).unwrap();
            assert!(admitted.await.unwrap().unwrap().is_some());
            reoffer.await.unwrap();
        } else {
            let caller = caller.clone();
            let mut entered = Some(entered);
            let reoffered = tokio::spawn(async move {
                storage
                    .append_assignment_fenced_delivery(&original, &caller, move |_, previous| {
                        assert_eq!(previous, Some("old"));
                        entered.take().unwrap().send(()).unwrap();
                        resume.recv_timeout(Duration::from_secs(5)).unwrap();
                        Ok(("new".into(), true))
                    })
                    .await
            });
            locked.await.unwrap();
            let mut admit = Box::pin(f.storage.append_delivery_input_admission(
                &delivery,
                "node",
                DeliveryInputBinding {
                    generation: "old",
                    expected_session_id: "session-worker",
                    bind_event_id: &bind,
                },
                (1000, 1000),
                || panic!("the old generation cannot reach a committed admission"),
            ));
            poll_while_writer_is_held(admit.as_mut()).await;
            release.send(()).unwrap();
            reoffered.await.unwrap().unwrap();
            assert!(matches!(
                admit.await,
                Err(LedgerError::DeliveryTransition(
                    TransitionError::InvalidReceiptEvidence
                ))
            ));
            assert!(matches!(
                f.lifecycle
                    .bind_delivery_session_for_offer(
                        "node",
                        &bind_command,
                        evidence.clone(),
                        Some("raw-worker".into()),
                        Some("old"),
                        || Ok(())
                    )
                    .await,
                Err(DeliveryReceiptError::Ledger(
                    LedgerError::DeliveryTransition(
                        TransitionError::DeliveryOfferGenerationMismatch
                    )
                ))
            ));
            let new_bind_command = DeliveryCommand {
                command_id: "race-bind-new",
                delivery: &delivery,
                occurred_at: 4,
            };
            let new_bind = f
                .lifecycle
                .bind_delivery_session_for_offer(
                    "node",
                    &new_bind_command,
                    evidence,
                    Some("raw-worker".into()),
                    Some("new"),
                    || Ok(()),
                )
                .await
                .unwrap();
            assert_ne!(new_bind, bind);
            assert!(matches!(
                f.storage
                    .append_delivery_input_admission(
                        &delivery,
                        "node",
                        DeliveryInputBinding {
                            generation: "new",
                            expected_session_id: "session-worker",
                            bind_event_id: &bind,
                        },
                        (1000, 1000),
                        || panic!("a superseded Bind cannot authorize input"),
                    )
                    .await,
                Err(LedgerError::DeliveryTransition(
                    TransitionError::InvalidReceiptEvidence
                ))
            ));
            for expected_permit in [true, false] {
                let result = f
                    .storage
                    .append_delivery_input_admission(
                        &delivery,
                        "node",
                        DeliveryInputBinding {
                            generation: "new",
                            expected_session_id: "session-worker",
                            bind_event_id: &new_bind,
                        },
                        (1000, 1000),
                        || Ok(()),
                    )
                    .await;
                if expected_permit {
                    assert!(result.unwrap().is_some());
                } else {
                    assert!(matches!(
                        result,
                        Ok(None)
                            | Err(LedgerError::DeliveryTransition(
                                TransitionError::DeliveryInputAlreadyAdmitted
                            ))
                    ));
                }
            }
        }
        let rows = f.storage.read_run_events(&f.run).await.unwrap();
        let admitted = rows
            .iter()
            .filter(|row| {
                matches!(
                    row.entry.event.transition,
                    RunTransition::AdmitDeliveryInput { .. }
                )
            })
            .count();
        let replaced = rows
            .iter()
            .filter(|row| {
                matches!(
                    row.entry.event.transition,
                    RunTransition::ReserveFencedDeliveryOffer {
                        previous_generation: Some(_),
                        ..
                    }
                )
            })
            .count();
        assert_eq!(
            (admitted, replaced),
            if admission_first { (1, 0) } else { (1, 1) }
        );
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
            .defer_delivery("node", &command, "next-generation", reason, None)
            .await,
        Err(DeliveryReceiptError::Ledger(
            LedgerError::DeliveryTransition(TransitionError::DeliveryOfferGenerationMismatch)
        ))
    ));
    let first = fixture
        .lifecycle
        .defer_delivery("node", &command, "first-generation", reason, None)
        .await
        .unwrap();
    assert_eq!(
        fixture
            .lifecycle
            .defer_delivery("node", &command, "first-generation", reason, None)
            .await
            .unwrap(),
        first
    );
    assert_eq!(
        fixture
            .lifecycle
            .defer_delivery("node", &command, "next-generation", reason, None)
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
    let evidence = || {
        DeliveryReceiptEvidence::AgentHook(DeliveryHookEvidence {
            session_id: "native-session".into(),
            ..hook.clone()
        })
    };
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
        .bind_delivery_session(node, &bind, hook.clone(), Some("native-session".into()))
        .await
        .unwrap();
    assert_eq!(
        f.lifecycle
            .bind_delivery_session(node, &bind, hook.clone(), Some("native-session".into()))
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
        session_id: "native-session".into(),
        token_digest: [8; 32],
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

async fn reserved_delivery_with_result() -> (Fixture, AssignmentId, DeliveryId, String) {
    let f = seated_run().await;
    let assignment = Assignment {
        id: AssignmentId("input-task".into()),
        member: MemberId("worker".into()),
        summary: "Run the example".into(),
        touching: vec![],
        acceptance: vec!["The example runs".into()],
    };
    let command = |command_id| RunCommand {
        run: &f.run,
        command_id,
        occurred_at: 2,
    };
    f.lifecycle
        .assign_with_delivery(
            &command("issue-input"),
            &f.leader,
            assignment.clone(),
            |_| Ok("generation".into()),
        )
        .await
        .unwrap();
    let delivery = DeliveryId("delivery:issue-input".into());
    let binding = f
        .lifecycle
        .bind_delivery_session(
            "node",
            &DeliveryCommand {
                delivery: &delivery,
                command_id: "bind-input",
                occurred_at: 2,
            },
            azami_formation::DeliveryHookEvidence {
                session_id: "session-worker".into(),
                token_digest: [7; 32],
            },
            Some("native-session".into()),
        )
        .await
        .unwrap();
    f.lifecycle
        .report(
            &command("input-result"),
            &f.assignee,
            &assignment.id,
            ReportId("result".into()),
            ReportKind::Result,
        )
        .await
        .unwrap();
    (f, assignment.id, delivery, binding)
}

#[tokio::test]
async fn a_closed_assignment_cannot_admit_its_reserved_delivery() {
    let (f, assignment, delivery, binding) = reserved_delivery_with_result().await;
    let command = |command_id| RunCommand {
        run: &f.run,
        command_id,
        occurred_at: 3,
    };
    f.lifecycle
        .close_assignment(&command("close-input"), &f.leader, &assignment)
        .await
        .unwrap();
    assert!(matches!(
        f.storage
            .append_delivery_input_admission(
                &delivery,
                "node",
                DeliveryInputBinding {
                    generation: "generation",
                    expected_session_id: "session-worker",
                    bind_event_id: &binding,
                },
                (100, 10),
                || Ok(()),
            )
            .await,
        Err(LedgerError::DeliveryTransition(
            TransitionError::AssignmentClosed
        ))
    ));
}

#[tokio::test]
async fn one_admission_blocks_closure_and_end_until_receipt() {
    let (f, assignment, delivery, bind) = reserved_delivery_with_result().await;
    let command = |command_id| RunCommand {
        run: &f.run,
        command_id,
        occurred_at: 3,
    };
    let begin = |generation| {
        f.storage.append_delivery_input_admission(
            &delivery,
            "node",
            DeliveryInputBinding {
                generation,
                expected_session_id: "session-worker",
                bind_event_id: &bind,
            },
            (60_000, 60_000),
            || Ok(()),
        )
    };
    assert!(matches!(
        begin("another-generation").await,
        Err(LedgerError::DeliveryTransition(
            TransitionError::DeliveryOfferGenerationMismatch
        ))
    ));
    let rejected = f
        .storage
        .append_delivery_input_admission(
            &delivery,
            "node",
            DeliveryInputBinding {
                generation: "generation",
                expected_session_id: "session-worker",
                bind_event_id: &bind,
            },
            (60_000, 60_000),
            || Err(LedgerError::WorkerDeliveryConnectionExpired),
        )
        .await;
    assert_eq!(rejected, Err(LedgerError::WorkerDeliveryConnectionExpired));
    // A rejected commit must release the writer without consuming the admission.
    let admission = begin("generation").await.unwrap().unwrap();
    assert!(!admission.is_empty());
    assert!(matches!(
        begin("generation").await,
        Err(LedgerError::DeliveryTransition(
            TransitionError::DeliveryInputAlreadyAdmitted
        ))
    ));
    for error in [
        f.lifecycle
            .close_assignment(&command("close"), &f.leader, &assignment)
            .await
            .unwrap_err(),
        f.lifecycle
            .end(&command("end"), &f.leader)
            .await
            .unwrap_err(),
    ] {
        assert!(matches!(
            error,
            RunCommandError::Ledger(LedgerError::DeliveryTransition(
                TransitionError::DeliveryInputUnresolved { .. }
            ))
        ));
    }
    assert!(matches!(
        f.lifecycle
            .abandon_delivery_input(
                &command("abandon"),
                &RunPrincipal::deployment_operator(),
                delivery.clone(),
                "Unknown".into(),
                |_, _, _| Ok(()),
            )
            .await,
        Err(RunCommandError::Ledger(LedgerError::DeliveryTransition(
            TransitionError::DeliveryInputLeaseActive { .. }
        )))
    ));
    f.lifecycle
        .record_delivery_receipt(
            "node",
            &DeliveryCommand {
                delivery: &delivery,
                command_id: "receipt",
                occurred_at: 4,
            },
            None,
            DeliveryReceiptEvidence::PaneHandoff,
        )
        .await
        .unwrap();
    f.lifecycle
        .close_assignment(&command("close"), &f.leader, &assignment)
        .await
        .unwrap();
    f.lifecycle.end(&command("end"), &f.leader).await.unwrap();
    assert!(matches!(
        begin("generation").await,
        Err(LedgerError::DeliveryTransition(TransitionError::RunEnded))
    ));
}

#[tokio::test]
async fn end_identifies_the_unresolved_delivery_even_when_a_newer_offer_is_pending() {
    let (f, _, delivery, bind) = reserved_delivery_with_result().await;
    f.storage
        .append_delivery_input_admission(
            &delivery,
            "node",
            DeliveryInputBinding {
                generation: "generation",
                expected_session_id: "session-worker",
                bind_event_id: &bind,
            },
            (60_000, 0),
            || Ok(()),
        )
        .await
        .unwrap()
        .unwrap();
    let command = |id| RunCommand {
        run: &f.run,
        command_id: id,
        occurred_at: 4,
    };
    f.lifecycle
        .assign_with_delivery(
            &command("later-offer"),
            &f.leader,
            Assignment {
                id: AssignmentId("later-assignment".into()),
                member: MemberId("worker".into()),
                summary: "A later offer".into(),
                touching: vec![],
                acceptance: vec!["Result".into()],
            },
            |_| Ok("generation".into()),
        )
        .await
        .unwrap();
    let operator = RunPrincipal::deployment_operator();
    let status = f.lifecycle.read_status(&operator, &f.run).await.unwrap();
    assert_eq!(status.pending_deliveries, 2);
    assert!(matches!(
        f.lifecycle.end(&command("end"), &operator).await,
        Err(RunCommandError::Ledger(LedgerError::DeliveryTransition(
            TransitionError::DeliveryInputUnresolved { delivery: blocked }
        ))) if blocked == delivery
    ));
}

#[tokio::test]
async fn capacity_deferral_preserves_an_existing_different_outcome() {
    let capacity = DeliveryDeferralReason::WorkerAtCapacity;
    let unroutable = DeliveryDeferralReason::NoEligibleNativeRoute;
    use azami_formation::{
        DeliveryNativeRoute, DeliveryNonSubmission, DeliveryNonSubmissionReason,
        DeliveryNonSubmissionReport,
    };
    let expired = DeliveryNonSubmissionReport {
        admission_event_id: None,
        details: DeliveryNonSubmission {
            route: DeliveryNativeRoute::SessionQueue,
            reason: DeliveryNonSubmissionReason::DeadlineExpired,
        },
    };
    for (first, second) in [(unroutable, capacity), (capacity, unroutable)] {
        let (f, _, delivery, _) = reserved_delivery_with_result().await;
        let report = DeliveryCommand {
            delivery: &delivery,
            command_id: "deferral",
            occurred_at: 4,
        };
        f.lifecycle
            .defer_delivery(
                "node",
                &report,
                "generation",
                first,
                (first == unroutable).then_some(expired),
            )
            .await
            .unwrap();
        let before = f.storage.read_run_events(&f.run).await.unwrap();
        let capacity = f
            .lifecycle
            .defer_delivery(
                "node",
                &report,
                "generation",
                second,
                (second == unroutable).then_some(expired),
            )
            .await
            .unwrap_err();
        assert!(matches!(
            capacity,
            azami_application::DeliveryReceiptError::Ledger(LedgerError::DeliveryTransition(
                TransitionError::DeliveryOutcomeRecorded
            ))
        ));
        assert_eq!(f.storage.read_run_events(&f.run).await.unwrap(), before);
    }
}

#[tokio::test]
async fn capacity_deferral_preserves_the_first_generation_and_is_visible() {
    let (f, _, delivery, _) = reserved_delivery_with_result().await;
    let command = DeliveryCommand {
        delivery: &delivery,
        command_id: "capacity",
        occurred_at: 4,
    };
    let reason = DeliveryDeferralReason::WorkerAtCapacity;
    assert!(matches!(
        f.lifecycle
            .defer_delivery("node", &command, "wrong", reason, None)
            .await,
        Err(azami_application::DeliveryReceiptError::Ledger(
            LedgerError::DeliveryTransition(TransitionError::DeliveryOfferGenerationMismatch)
        ))
    ));
    let event = f
        .lifecycle
        .defer_delivery("node", &command, "generation", reason, None)
        .await
        .unwrap();
    assert_eq!(
        f.lifecycle
            .defer_delivery("node", &command, "generation", reason, None)
            .await
            .unwrap(),
        event
    );
    assert!(matches!(
        f.lifecycle
            .defer_delivery("node", &command, "wrong", reason, None)
            .await,
        Err(azami_application::DeliveryReceiptError::Ledger(
            LedgerError::CommandConflict
        ))
    ));
    let status = f.lifecycle.read_status(&f.leader, &f.run).await.unwrap();
    assert_eq!(status.pending_deliveries, 0);
    assert_eq!(status.latest_delivery_deferral.unwrap().reason, reason);
    let inbox = f
        .lifecycle
        .read_inbox(&f.leader, &f.run, &MemberId("leader".into()), 0)
        .await
        .unwrap();
    assert!(
        inbox
            .entries
            .into_iter()
            .filter_map(|row| row.delivery_deferral)
            .any(|notice| notice.delivery == delivery && notice.reason == reason)
    );
}

#[tokio::test]
async fn an_expired_offer_can_be_deferred_without_an_input_admission() {
    use azami_formation::{
        DeliveryNativeRoute, DeliveryNonSubmission, DeliveryNonSubmissionReason,
        DeliveryNonSubmissionReport,
    };

    let (f, _, delivery, _) = reserved_delivery_with_result().await;
    let command = DeliveryCommand {
        delivery: &delivery,
        command_id: "expired",
        occurred_at: 4,
    };
    let report = |reason| DeliveryNonSubmissionReport {
        admission_event_id: None,
        details: DeliveryNonSubmission {
            route: DeliveryNativeRoute::SessionSocket,
            reason,
        },
    };
    let reason = DeliveryDeferralReason::NoEligibleNativeRoute;
    assert!(matches!(
        f.lifecycle
            .defer_delivery(
                "node",
                &command,
                "generation",
                reason,
                Some(report(DeliveryNonSubmissionReason::Unavailable))
            )
            .await,
        Err(azami_application::DeliveryReceiptError::Ledger(
            LedgerError::DeliveryTransition(TransitionError::InvalidReceiptEvidence)
        ))
    ));
    let expired = report(DeliveryNonSubmissionReason::DeadlineExpired);
    f.lifecycle
        .defer_delivery("node", &command, "generation", reason, Some(expired))
        .await
        .unwrap();
    let status = f.lifecycle.read_status(&f.leader, &f.run).await.unwrap();
    assert_eq!(status.pending_deliveries, 0);
    assert_eq!(
        status.latest_delivery_deferral.unwrap().non_submission,
        Some(expired.details)
    );
}

#[tokio::test]
async fn verified_non_submission_defers_once_and_releases_closure() {
    let (f, assignment, delivery, bind) = reserved_delivery_with_result().await;
    let admission = f
        .storage
        .append_delivery_input_admission(
            &delivery,
            "node",
            DeliveryInputBinding {
                generation: "generation",
                expected_session_id: "session-worker",
                bind_event_id: &bind,
            },
            (60_000, 60_000),
            || Ok(()),
        )
        .await
        .unwrap()
        .unwrap();
    let reason = DeliveryDeferralReason::NoEligibleNativeRoute;
    let report = DeliveryCommand {
        delivery: &delivery,
        command_id: "no-input",
        occurred_at: 4,
    };
    use azami_formation::{
        DeliveryNativeRoute, DeliveryNonSubmission, DeliveryNonSubmissionReason,
        DeliveryNonSubmissionReport,
    };
    let details = DeliveryNonSubmission {
        route: DeliveryNativeRoute::SessionQueue,
        reason: DeliveryNonSubmissionReason::RejectedBeforeInput,
    };
    let publish = async |node: &str, generation: &str, event: Option<&str>| {
        f.lifecycle
            .defer_delivery(
                node,
                &report,
                generation,
                reason,
                event.map(|id| DeliveryNonSubmissionReport {
                    admission_event_id: Some(id),
                    details,
                }),
            )
            .await
    };
    let command = |command_id| RunCommand {
        run: &f.run,
        command_id,
        occurred_at: 5,
    };
    for error in [
        publish("other-node", "generation", Some(&admission))
            .await
            .unwrap_err(),
        publish("node", "new-generation", Some(&admission))
            .await
            .unwrap_err(),
        publish("node", "generation", Some(&bind))
            .await
            .unwrap_err(),
        publish("node", "generation", None).await.unwrap_err(),
    ] {
        assert!(matches!(
            error,
            azami_application::DeliveryReceiptError::UnknownDelivery
                | azami_application::DeliveryReceiptError::Ledger(LedgerError::DeliveryTransition(
                    _
                ))
        ));
    }
    assert!(matches!(
        f.lifecycle
            .close_assignment(&command("close"), &f.leader, &assignment)
            .await,
        Err(RunCommandError::Ledger(LedgerError::DeliveryTransition(
            TransitionError::DeliveryInputUnresolved { .. }
        )))
    ));
    let deferred = publish("node", "generation", Some(&admission))
        .await
        .unwrap();
    assert_eq!(
        publish("node", "generation", Some(&admission))
            .await
            .unwrap(),
        deferred
    );
    assert!(matches!(
        publish("node", "new-generation", Some(&admission)).await,
        Err(azami_application::DeliveryReceiptError::Ledger(
            LedgerError::CommandConflict
        ))
    ));
    for viewer in [&f.leader, &RunPrincipal::deployment_operator()] {
        let status = f.lifecycle.read_status(viewer, &f.run).await.unwrap();
        assert_eq!(status.pending_deliveries, 0);
        assert_eq!(status.deferred_deliveries, 1);
        let notice = status.latest_delivery_deferral.unwrap();
        assert_eq!(notice.delivery, delivery);
        assert_eq!(notice.non_submission, Some(details));
        assert!(status.delivery_receipts.is_empty());
    }
    let inbox = f
        .lifecycle
        .read_inbox(&f.leader, &f.run, &MemberId("leader".into()), 0)
        .await
        .unwrap();
    let notices = inbox
        .entries
        .into_iter()
        .filter_map(|entry| entry.delivery_deferral)
        .collect::<Vec<_>>();
    let [notice] = notices.as_slice() else {
        panic!("expected one deferred notice");
    };
    assert_eq!(notice.delivery, delivery);
    assert_eq!(notice.reason, reason);
    assert_eq!(notice.non_submission, Some(details));
    f.lifecycle
        .close_assignment(&command("close"), &f.leader, &assignment)
        .await
        .unwrap();
    f.lifecycle.end(&command("end"), &f.leader).await.unwrap();
    assert_eq!(
        publish("node", "generation", Some(&admission))
            .await
            .unwrap(),
        deferred
    );
}

#[tokio::test]
async fn late_evidence_is_read_only_and_does_not_change_command_replays() {
    let (f, assignment, delivery, bind) = reserved_delivery_with_result().await;
    let command = |command_id| RunCommand {
        run: &f.run,
        command_id,
        occurred_at: 4,
    };
    let operator = RunPrincipal::deployment_operator();
    assert!(matches!(
        f.lifecycle
            .abandon_delivery_input(
                &command("abandon"),
                &f.leader,
                delivery.clone(),
                "Unknown".into(),
                |_, _, _| Ok(()),
            )
            .await,
        Err(RunCommandError::Authorization(
            RunAuthorizationError::Denied
        ))
    ));
    f.lifecycle
        .close_assignment(&command("close"), &f.leader, &assignment)
        .await
        .unwrap();
    let canceled = AssignmentId("canceled-work".into());
    let cancellation_reason = "The remaining work was withdrawn";
    f.lifecycle
        .assign_with_delivery(
            &command("issue-canceled-work"),
            &f.leader,
            Assignment {
                id: canceled.clone(),
                member: MemberId("worker".into()),
                summary: "Review the remaining work".into(),
                touching: vec![],
                acceptance: vec!["Record findings".into()],
            },
            |_| Ok("generation".into()),
        )
        .await
        .unwrap();
    f.lifecycle
        .cancel_assignment(
            &command("cancel-work"),
            &f.leader,
            canceled.clone(),
            cancellation_reason.into(),
        )
        .await
        .unwrap();
    f.lifecycle.end(&command("end"), &operator).await.unwrap();
    assert_eq!(
        f.storage
            .append_delivery_input_admission(
                &delivery,
                "node",
                DeliveryInputBinding {
                    generation: "generation",
                    expected_session_id: "session-worker",
                    bind_event_id: &bind,
                },
                (100, 10),
                || Ok(()),
            )
            .await,
        Err(LedgerError::DeliveryTransition(TransitionError::RunEnded))
    );
    assert!(f.lifecycle.read_status(&f.leader, &f.run).await.is_err());
    let receipt = f
        .lifecycle
        .record_delivery_receipt(
            "node",
            &DeliveryCommand {
                delivery: &delivery,
                command_id: "late",
                occurred_at: 5,
            },
            None,
            DeliveryReceiptEvidence::PaneHandoff,
        )
        .await
        .unwrap();
    f.lifecycle
        .report(
            &command("input-result"),
            &f.assignee,
            &assignment,
            ReportId("result".into()),
            ReportKind::Result,
        )
        .await
        .unwrap();
    f.lifecycle
        .assign_with_delivery(
            &command("issue-input"),
            &f.leader,
            Assignment {
                id: assignment.clone(),
                member: MemberId("worker".into()),
                summary: "Run the example".into(),
                touching: vec![],
                acceptance: vec!["The example runs".into()],
            },
            |_| panic!("a recorded Assignment must not be dispatched again"),
        )
        .await
        .unwrap();
    for reader in [&operator, &f.leader] {
        let status = f.lifecycle.read_status(reader, &f.run).await.unwrap();
        assert!(status.ended);
        assert_eq!(status.delivery_receipts.len(), 1);
        assert_eq!(status.delivery_receipts[0].receipt.event_id, receipt);
        assert!(status.delivery_receipts[0].receipt.after_run_end);
    }
    let status = f.lifecycle.read_status(&operator, &f.run).await.unwrap();
    assert_eq!(status.canceled_assignments, 1);
    let notice = status.latest_assignment_cancellation.unwrap();
    assert_eq!(notice.assignment, canceled);
    assert_eq!(notice.reason, cancellation_reason);
    let status = f.lifecycle.read_status(&f.leader, &f.run).await.unwrap();
    assert_eq!(status.canceled_assignments, 0);
    assert!(status.latest_assignment_cancellation.is_none());

    assert!(f.lifecycle.read_status(&f.assignee, &f.run).await.is_err());
    assert!(
        f.lifecycle
            .read_inbox(&f.leader, &f.run, &MemberId("leader".into()), 0)
            .await
            .is_err()
    );
}
