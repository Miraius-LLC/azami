use std::sync::Arc;

use azami_application::{
    DeliveryCommand, DeliveryReceiptError, DeliveryReceiptEvidence, InitialSeating, LoadRunError,
    ReadRunError, RunAuthorizationError, RunCommand, RunCommandError, RunLifecycle, RunPrincipal,
    SeatingCommand,
};
use azami_formation::{
    DeliveryDeferralReason, DeliveryId, DeliveryInputBinding, FormationDefinition, MemberId,
    ReportId, ReportKind, RoleId, RunId, RunStart, RunTransition, SeatBinding, SeatingActor,
    SeatingChange, Task, TaskId, TransitionError,
};
use azami_storage::{InputExpiryOutcome, LedgerError, MigrationMode, Storage};

struct Fixture {
    storage: Arc<Storage>,
    lifecycle: RunLifecycle,
    run: RunId,
    leader: RunPrincipal,
    assignee: RunPrincipal,
    stale_leader: RunPrincipal,
    initial_event_count: usize,
    sqlite_fixture: Option<azami_storage::test_fixtures::SqliteFixture>,
}

async fn seated_run() -> Fixture {
    let sqlite_fixture = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    let mut fixture = seated_run_in(sqlite_fixture.url()).await;
    fixture.sqlite_fixture = Some(sqlite_fixture);
    fixture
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
        window_id: None,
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
                enrolled_create: None,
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
        placement_event: None,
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
            window_id: None,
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
        sqlite_fixture: None,
    }
}

#[tokio::test]
async fn fenced_assignment_retry_replaces_an_unadmitted_offer_once() {
    async fn assert_pending_notice(f: &Fixture) {
        let status = f
            .lifecycle
            .read_status_with_entry(&RunPrincipal::deployment_operator(), &f.run, None)
            .await
            .unwrap();
        assert_eq!(status.pending_deliveries, 1);
        let pending = status.latest_pending_delivery.unwrap();
        assert_eq!(pending.delivery.0, "delivery:assign");
        assert_eq!(pending.task.0, "task");

        let inbox = f
            .lifecycle
            .read_inbox_with_entry(
                &f.leader,
                &f.run,
                &MemberId("leader".into()),
                None,
                false,
                None,
            )
            .await
            .unwrap();
        assert_eq!(inbox.entries.len(), 2);
        assert_eq!(
            inbox.entries[0].kind,
            azami_application::InboxKind::TaskIssued
        );
        let pending_entry = &inbox.entries[1];
        assert_eq!(
            pending_entry.kind,
            azami_application::InboxKind::DeliveryPending
        );
        assert_eq!(
            pending_entry.pending_delivery.as_ref().unwrap().delivery,
            pending.delivery
        );
    }

    let f = seated_run().await;
    let task = Task {
        id: TaskId("task".into()),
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
        .create_task_with_fenced_delivery_ordered(
            &command,
            &f.leader,
            task.clone(),
            azami_storage::TaskOfferChecks::default(),
            |_, old| {
                assert_eq!(old, None);
                Ok(("old".into(), true))
            },
        )
        .await
        .unwrap();
    assert_pending_notice(&f).await;

    let replay = f
        .lifecycle
        .create_task_with_fenced_delivery_ordered(
            &command,
            &f.leader,
            task.clone(),
            azami_storage::TaskOfferChecks::default(),
            |_, old| {
                assert_eq!(old, Some("old"));
                Ok(("new".into(), true))
            },
        )
        .await
        .unwrap();
    assert_eq!(replay.sequences, issued.sequences);
    assert_pending_notice(&f).await;

    f.lifecycle
        .create_task_with_fenced_delivery_ordered(
            &command,
            &f.leader,
            task,
            azami_storage::TaskOfferChecks::default(),
            |_, old| {
                assert_eq!(old, Some("new"));
                Err(DeliveryDeferralReason::WorkerUnavailable)
            },
        )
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
        let task = TaskId(id.into());
        let assigned = f
            .lifecycle
            .create_task_with_fenced_delivery_ordered(
                &RunCommand {
                    run: &f.run,
                    command_id: id,
                    occurred_at: 2,
                },
                &f.leader,
                Task {
                    id: task.clone(),
                    member: MemberId(recipient.into()),
                    summary: "Check the fixture".into(),
                    touching: vec![],
                    acceptance: vec!["Finish".into()],
                },
                azami_storage::TaskOfferChecks::default(),
                |_, previous| {
                    if previous.is_some() {
                        return Err(azami_formation::DeliveryDeferralReason::WorkerUnavailable);
                    }
                    Ok(("original".into(), false))
                },
            )
            .await
            .unwrap();
        f.lifecycle
            .cancel_task_with_entry(
                &RunCommand {
                    run: &f.run,
                    command_id: &format!("cancel-{id}"),
                    occurred_at: 3,
                },
                &f.leader,
                task,
                reason.into(),
                None,
            )
            .await
            .unwrap();
        let after = *assigned.sequences.last().unwrap();
        if recipient == "worker" {
            let first = f
                .lifecycle
                .read_inbox_with_entry(&f.assignee, &f.run, &member, None, false, None)
                .await
                .unwrap();
            let page = f
                .lifecycle
                .read_inbox_with_entry(
                    &f.assignee,
                    &f.run,
                    &member,
                    Some(&first.cursor_after(after)),
                    false,
                    None,
                )
                .await
                .unwrap();
            assert_eq!(page.entries.len(), 2);
            assert_eq!(
                page.entries[1].kind,
                azami_application::InboxKind::CancellationNotice
            );
            assert_eq!(page.entries[1].cancellation_notices.len(), 1);
            assert_eq!(
                page.entries[0].kind,
                azami_application::InboxKind::TaskCanceled
            );
            assert_eq!(
                page.entries[0].task_cancellation.as_ref().unwrap().reason,
                reason
            );
        }
    }

    for (principal, count, expected) in [
        (&operator, 2, "lead-task"),
        (&f.leader, 2, "lead-task"),
        (&f.assignee, 1, "worker-task"),
    ] {
        let status = f
            .lifecycle
            .read_status_with_entry(principal, &f.run, None)
            .await
            .unwrap();
        assert_eq!(status.canceled_tasks, count);
        assert_eq!(status.latest_task_cancellation.unwrap().task.0, expected);
    }
    let inbox = f
        .lifecycle
        .read_inbox_with_entry(&f.assignee, &f.run, &member, None, false, None)
        .await
        .unwrap();
    assert_eq!(inbox.entries.len(), 3);
    assert_eq!(
        inbox.entries[0].kind,
        azami_application::InboxKind::TaskIssued
    );
    assert_eq!(
        inbox.entries[0].task_cancellation.as_ref().unwrap().reason,
        "Work withdrawn"
    );
    assert_eq!(
        inbox.entries[1].kind,
        azami_application::InboxKind::TaskCanceled
    );

    let coordinator_inbox = f
        .lifecycle
        .read_inbox_with_entry(
            &f.leader,
            &f.run,
            &MemberId("leader".into()),
            None,
            false,
            None,
        )
        .await
        .unwrap();
    let cancellations: Vec<_> = coordinator_inbox
        .entries
        .iter()
        .filter(|entry| entry.kind == azami_application::InboxKind::TaskCanceled)
        .map(|entry| {
            let notice = entry.task_cancellation.as_ref().unwrap();
            (notice.task.0.as_str(), notice.reason.as_str())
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
    let task = TaskId("transferred-task".into());
    let recipient = MemberId("worker".into());
    let successor = MemberId("successor".into());
    let role = RoleId("contributor".into());
    let binding = SeatBinding {
        window_id: None,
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
        .create_task_with_fenced_delivery_ordered(
            &command("issue-transfer", 2),
            &f.leader,
            Task {
                id: task.clone(),
                member: recipient.clone(),
                summary: "Review the example".into(),
                touching: vec![],
                acceptance: vec!["Record findings".into()],
            },
            azami_storage::TaskOfferChecks::default(),
            |_, previous| {
                if previous.is_some() {
                    return Err(azami_formation::DeliveryDeferralReason::WorkerUnavailable);
                }
                Ok(("generation".into(), false))
            },
        )
        .await
        .unwrap();
    let transfer = [SeatingChange::Transfer {
        role: role.clone(),
        outgoing: recipient.clone(),
        successor: successor.clone(),
        binding: binding.clone(),
        tasks: vec![task.clone()],
    }];
    let handed_over = f
        .lifecycle
        .seat_with_admission(
            &command("transfer", 3),
            &f.leader,
            &issued.projection.seating_revision(&transfer),
            &transfer,
            None,
            azami_storage::SeatingAdmission::new(|_| true),
        )
        .await
        .unwrap();
    let reason = "The example was withdrawn";
    f.lifecycle
        .cancel_task_with_entry(
            &command("cancel-transfer", 4),
            &f.leader,
            task.clone(),
            reason.into(),
            None,
        )
        .await
        .unwrap();

    let principal = RunPrincipal::Member {
        placement_event: None,
        run: f.run.clone(),
        member: successor.clone(),
        role,
        binding,
    };
    let inbox = f
        .lifecycle
        .read_inbox_with_entry(&principal, &f.run, &successor, None, false, None)
        .await
        .unwrap();
    assert_eq!(inbox.entries.len(), 3);
    assert_eq!(
        inbox.entries[2].kind,
        azami_application::InboxKind::CancellationNotice
    );
    assert_eq!(
        inbox.entries[2].cancellation_notices[0].member_id,
        successor.0
    );
    for (entry, kind) in inbox.entries.iter().zip([
        azami_application::InboxKind::TaskHandedOver,
        azami_application::InboxKind::TaskCanceled,
    ]) {
        assert_eq!(entry.kind, kind);
        assert_eq!(entry.task, task);
        assert_eq!(entry.task_cancellation.as_ref().unwrap().reason, reason);
    }
    let after = *handed_over.sequences.last().unwrap();
    let update = f
        .lifecycle
        .read_inbox_with_entry(
            &principal,
            &f.run,
            &successor,
            Some(&inbox.cursor_after(after)),
            false,
            None,
        )
        .await
        .unwrap();
    assert_eq!(update.entries, inbox.entries[1..]);
    let former_recipient = f
        .lifecycle
        .read_inbox_with_entry(&f.assignee, &f.run, &recipient, None, false, None)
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
    let task = Task {
        id: TaskId("task".into()),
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
        .create_task_with_fenced_delivery_ordered(
            &command,
            &f.leader,
            task.clone(),
            azami_storage::TaskOfferChecks::default(),
            |_, previous| {
                if previous.is_some() {
                    return Err(azami_formation::DeliveryDeferralReason::WorkerUnavailable);
                }
                Ok(("old".into(), false))
            },
        )
        .await
        .unwrap();
    let replay = f
        .lifecycle
        .create_task_with_fenced_delivery_ordered(
            &command,
            &f.leader,
            task,
            azami_storage::TaskOfferChecks::default(),
            |_, _| panic!("a legacy reservation cannot prove that input was fenced"),
        )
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
        let task = Task {
            id: TaskId("task".into()),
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
            .create_task_with_fenced_delivery_ordered(
                &command,
                &f.leader,
                task,
                azami_storage::TaskOfferChecks::default(),
                |_, previous| {
                    assert_eq!(previous, None);
                    Ok(("old".into(), true))
                },
            )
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
            .bind_delivery_session_with_credential(
                ("node", None),
                &bind_command,
                azami_formation::DeliveryBindEvidence::native(
                    evidence.clone(),
                    Some("raw-worker".into()),
                ),
                false,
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
                    .append_delivery_input_with_credential(
                        &delivery,
                        "node",
                        DeliveryInputBinding {
                            generation: "old",
                            expected_session_id: "session-worker",
                            bind_event_id: &bind,
                        },
                        (1000, 1000),
                        None,
                        {
                            let confirm = move || {
                                entered.send(()).unwrap();
                                resume.recv_timeout(Duration::from_secs(5)).unwrap();
                                Ok(())
                            };
                            move |_| confirm()
                        },
                    )
                    .await
                    .map(|admission| admission.map(|admission| admission.event_id))
            });
            locked.await.unwrap();
            let mut reoffer = Box::pin(f.storage.append_task_fenced_delivery_ordered(
                &original,
                caller,
                azami_storage::TaskOfferChecks::default(),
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
                    .append_task_fenced_delivery_ordered(
                        &original,
                        &caller,
                        azami_storage::TaskOfferChecks::default(),
                        move |_, previous| {
                            assert_eq!(previous, Some("old"));
                            entered.take().unwrap().send(()).unwrap();
                            resume.recv_timeout(Duration::from_secs(5)).unwrap();
                            Ok(("new".into(), true))
                        },
                    )
                    .await
            });
            locked.await.unwrap();
            let mut admit = Box::pin(f.storage.append_delivery_input_with_credential(
                &delivery,
                "node",
                DeliveryInputBinding {
                    generation: "old",
                    expected_session_id: "session-worker",
                    bind_event_id: &bind,
                },
                (1000, 1000),
                None,
                |_| panic!("the old generation cannot reach a committed admission"),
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
                    .bind_delivery_session_with_credential(
                        ("node", None),
                        &bind_command,
                        azami_formation::DeliveryBindEvidence::native(
                            evidence.clone(),
                            Some("raw-worker".into())
                        ),
                        false,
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
                .bind_delivery_session_with_credential(
                    ("node", None),
                    &new_bind_command,
                    azami_formation::DeliveryBindEvidence::native(
                        evidence,
                        Some("raw-worker".into()),
                    ),
                    false,
                    Some("new"),
                    || Ok(()),
                )
                .await
                .unwrap();
            assert_ne!(new_bind, bind);
            assert!(matches!(
                f.storage
                    .append_delivery_input_with_credential(
                        &delivery,
                        "node",
                        DeliveryInputBinding {
                            generation: "new",
                            expected_session_id: "session-worker",
                            bind_event_id: &bind,
                        },
                        (1000, 1000),
                        None,
                        {
                            let confirm = || panic!("a superseded Bind cannot authorize input");
                            move |_| confirm()
                        }
                    )
                    .await
                    .map(|admission| admission.map(|admission| admission.event_id)),
                Err(LedgerError::DeliveryTransition(
                    TransitionError::InvalidReceiptEvidence
                ))
            ));
            for expected_permit in [true, false] {
                let result = f
                    .storage
                    .append_delivery_input_with_credential(
                        &delivery,
                        "node",
                        DeliveryInputBinding {
                            generation: "new",
                            expected_session_id: "session-worker",
                            bind_event_id: &new_bind,
                        },
                        (1000, 1000),
                        None,
                        {
                            let confirm = || Ok(());
                            move |_| confirm()
                        },
                    )
                    .await
                    .map(|admission| admission.map(|admission| admission.event_id));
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
    let task = |id: &str| Task {
        id: TaskId(id.into()),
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
        .create_task(
            &command("offer-deferred:assign"),
            &fixture.leader,
            task("prior"),
        )
        .await
        .unwrap();
    let issued = fixture
        .lifecycle
        .create_task_with_fenced_delivery_ordered(
            &command("assign"),
            &fixture.leader,
            task("task"),
            azami_storage::TaskOfferChecks::default(),
            |_, _| Err(DeliveryDeferralReason::WorkerUnavailable),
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
        .create_task_with_fenced_delivery_ordered(
            &command("assign"),
            &fixture.leader,
            task("task"),
            azami_storage::TaskOfferChecks::default(),
            |_, _| panic!("must not reserve again"),
        )
        .await
        .unwrap();
    assert_eq!(replayed, issued);

    let changed = Task {
        member: MemberId("absent".into()),
        ..task("task")
    };
    assert!(matches!(
        fixture
            .lifecycle
            .create_task_with_fenced_delivery_ordered(
                &command("new"),
                &fixture.leader,
                changed.clone(),
                azami_storage::TaskOfferChecks::default(),
                |_, _| panic!("must not reserve an absent seat"),
            )
            .await,
        Err(RunCommandError::TargetNotSeated)
    ));
    assert!(matches!(
        fixture
            .lifecycle
            .create_task_with_fenced_delivery_ordered(
                &command("assign"),
                &fixture.leader,
                changed,
                azami_storage::TaskOfferChecks::default(),
                |_, _| panic!("must not reserve conflicting input"),
            )
            .await,
        Err(RunCommandError::Ledger(LedgerError::CommandConflict))
    ));
}

#[tokio::test]
async fn only_the_reserved_worker_generation_can_defer_an_offer() {
    let fixture = seated_run().await;
    let task = Task {
        id: TaskId("task".into()),
        member: MemberId("worker".into()),
        summary: "Check the example".into(),
        touching: vec![],
        acceptance: vec!["The example runs".into()],
    };
    let create_task = RunCommand {
        run: &fixture.run,
        command_id: "assign",
        occurred_at: 2,
    };
    fixture
        .lifecycle
        .create_task_with_fenced_delivery_ordered(
            &create_task,
            &fixture.leader,
            task,
            azami_storage::TaskOfferChecks::default(),
            |binding, previous| {
                assert!(previous.is_none());
                assert_eq!(binding.pane_id, "pane-worker");
                assert_eq!(binding.session_id, "session-worker");
                Ok(("first-generation".into(), false))
            },
        )
        .await
        .unwrap();

    let status = fixture
        .lifecycle
        .read_status_with_entry(&RunPrincipal::deployment_operator(), &fixture.run, None)
        .await
        .unwrap();
    assert_eq!(status.pending_deliveries, 1);
    assert_eq!(
        status.latest_pending_delivery.unwrap().delivery.0,
        "delivery:assign"
    );
    let history = fixture
        .lifecycle
        .read_inbox_with_entry(
            &fixture.leader,
            &fixture.run,
            &MemberId("leader".into()),
            None,
            false,
            None,
        )
        .await
        .unwrap();
    let [issued, pending] = history.entries.as_slice() else {
        panic!("expected the Task issuance and pending Delivery in history");
    };
    assert_eq!(issued.kind, azami_application::InboxKind::TaskIssued);
    assert_eq!(issued.task.0, "task");
    assert_eq!(pending.kind, azami_application::InboxKind::DeliveryPending);
    let pending_delivery = pending.pending_delivery.as_ref().unwrap();
    assert_eq!(pending_delivery.delivery.0, "delivery:assign");
    assert_eq!(pending_delivery.task, issued.task);

    // A caller already used this request ID for unrelated work.
    let colliding_command = RunCommand {
        run: &fixture.run,
        command_id: "defer",
        occurred_at: 3,
    };
    fixture
        .lifecycle
        .create_task(
            &colliding_command,
            &fixture.leader,
            Task {
                id: TaskId("another-task".into()),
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
            .defer_delivery_with_credential(
                ("node", None),
                &command,
                "next-generation",
                reason,
                (None, None),
                || Ok(())
            )
            .await
            .map(|(event, _)| event),
        Err(DeliveryReceiptError::Ledger(
            LedgerError::DeliveryTransition(TransitionError::DeliveryOfferGenerationMismatch)
        ))
    ));
    let first = fixture
        .lifecycle
        .defer_delivery_with_credential(
            ("node", None),
            &command,
            "first-generation",
            reason,
            (None, None),
            || Ok(()),
        )
        .await
        .map(|(event, _)| event)
        .unwrap();
    assert_eq!(
        fixture
            .lifecycle
            .defer_delivery_with_credential(
                ("node", None),
                &command,
                "first-generation",
                reason,
                (None, None),
                || Ok(())
            )
            .await
            .map(|(event, _)| event)
            .unwrap(),
        first
    );
    assert_eq!(
        fixture
            .lifecycle
            .defer_delivery_with_credential(
                ("node", None),
                &command,
                "next-generation",
                reason,
                (None, None),
                || Ok(())
            )
            .await
            .map(|(event, _)| event)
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
        .read_status_with_entry(&RunPrincipal::deployment_operator(), &fixture.run, None)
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
        sqlite_fixture: _sqlite_fixture,
    } = seated_run().await;
    let RunPrincipal::Member {
        member, binding, ..
    } = &assignee
    else {
        panic!("the assignee is a Member");
    };
    let create_task = RunCommand {
        run: &run,
        command_id: "assign",
        occurred_at: 2,
    };
    let task = Task {
        id: TaskId("task".into()),
        member: member.clone(),
        summary: "Check the example".into(),
        touching: vec![],
        acceptance: vec!["The example runs".into()],
    };
    for caller in [&assignee, &stale_leader, &RunPrincipal::Worker] {
        assert!(matches!(
            lifecycle
                .create_task(&create_task, caller, task.clone())
                .await,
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
        .create_task(&create_task, &leader, task.clone())
        .await
        .unwrap();
    assert_eq!(
        lifecycle
            .create_task(&create_task, &leader, task.clone())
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
                .close_task_with_entry(&close, caller, &task.id, |_, _, _, _| Ok(()), None)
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
            .close_task_with_entry(&wrong_run, &leader, &task.id, |_, _, _, _| Ok(()), None)
            .await,
        Err(RunCommandError::Authorization(
            RunAuthorizationError::Denied
        ))
    ));
    assert!(matches!(
        lifecycle
            .close_task_with_entry(&close, &leader, &task.id, |_, _, _, _| Ok(()), None)
            .await,
        Err(RunCommandError::Ledger(LedgerError::TaskClosure(
            azami_formation::TransitionError::ResultRequired
        )))
    ));
    lifecycle
        .report_with_notification(
            &RunCommand {
                command_id: "progress",
                occurred_at: 3,
                run: &run,
            },
            &assignee,
            &task.id,
            ReportId("progress".into()),
            ReportKind::Progress,
            "Fixture report",
        )
        .await
        .map(|(result, _)| result)
        .unwrap();
    assert!(matches!(
        lifecycle
            .close_task_with_entry(&close, &leader, &task.id, |_, _, _, _| Ok(()), None)
            .await,
        Err(RunCommandError::Ledger(LedgerError::TaskClosure(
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
            .report_with_notification(
                &report,
                &leader,
                &task.id,
                report_id.clone(),
                ReportKind::Result,
                "Fixture report"
            )
            .await
            .map(|(result, _)| result),
        Err(RunCommandError::Authorization(
            RunAuthorizationError::Denied
        ))
    ));
    let reported = lifecycle
        .report_with_notification(
            &report,
            &assignee,
            &task.id,
            report_id.clone(),
            ReportKind::Result,
            "Fixture report",
        )
        .await
        .map(|(result, _)| result)
        .unwrap();
    assert_eq!(
        lifecycle
            .report_with_notification(
                &report,
                &assignee,
                &task.id,
                report_id.clone(),
                ReportKind::Result,
                "Fixture report"
            )
            .await
            .map(|(result, _)| result)
            .unwrap(),
        reported,
    );
    let end = RunCommand {
        run: &run,
        command_id: "end",
        occurred_at: 4,
    };
    assert!(matches!(
        lifecycle.end_with_entry(&end, &leader, None, None).await,
        Err(RunCommandError::Ledger(LedgerError::RunHasOpenTasks))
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
        .close_task_with_entry(&close, &leader, &task.id, |_, _, _, _| Ok(()), None)
        .await
        .unwrap();
    assert!(settled.projection.task(&task.id).unwrap().is_closed());
    let retry = RunCommand {
        occurred_at: 6,
        ..close
    };
    assert_eq!(
        lifecycle
            .close_task_with_entry(&retry, &leader, &task.id, |_, _, _, _| Ok(()), None)
            .await
            .unwrap(),
        settled
    );
    assert!(matches!(
        lifecycle
            .close_task_with_entry(&retry, &assignee, &task.id, |_, _, _, _| Ok(()), None)
            .await,
        Err(RunCommandError::Authorization(
            RunAuthorizationError::Denied
        ))
    ));
    assert!(matches!(
        lifecycle
            .close_task_with_entry(
                &retry,
                &leader,
                &TaskId("different".into()),
                |_, _, _, _| Ok(()),
                None
            )
            .await,
        Err(RunCommandError::Ledger(LedgerError::CommandConflict))
    ));
    let new_close = RunCommand {
        command_id: "new-close",
        ..retry
    };
    let rejected = lifecycle
        .close_task_with_entry(&new_close, &leader, &task.id, |_, _, _, _| Ok(()), None)
        .await;
    assert!(
        matches!(
            rejected,
            Err(RunCommandError::Ledger(LedgerError::TaskClosure(
                TransitionError::TaskClosed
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

    lifecycle
        .end_with_entry(&end, &leader, None, None)
        .await
        .unwrap();
    for command in [&retry, &new_close] {
        assert!(matches!(
            lifecycle
                .close_task_with_entry(command, &leader, &task.id, |_, _, _, _| Ok(()), None)
                .await,
            Err(RunCommandError::Authorization(
                RunAuthorizationError::RunEnded
            ))
        ));
    }
    let ended_history = storage.read_run_events(&run).await.unwrap();
    let assign_retry = lifecycle
        .create_task(&create_task, &leader, task.clone())
        .await;
    let report_retry = lifecycle
        .report_with_notification(
            &report,
            &assignee,
            &task.id,
            report_id.clone(),
            ReportKind::Result,
            "Fixture report",
        )
        .await
        .map(|(result, _)| result);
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
        .report_with_notification(
            &report,
            &assignee,
            &task.id,
            ReportId("different-result".into()),
            ReportKind::Result,
            "Fixture report",
        )
        .await
        .map(|(result, _)| result);
    assert!(matches!(
        changed_report,
        Err(RunCommandError::Ledger(LedgerError::CommandConflict))
    ));
    let new_assign = RunCommand {
        command_id: "new-assign",
        ..create_task
    };
    assert!(matches!(
        lifecycle.create_task(&new_assign, &leader, task).await,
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
        sqlite_fixture: _sqlite_fixture,
    } = seated_run().await;
    let end = RunCommand {
        run: &run,
        command_id: "end",
        occurred_at: 3,
    };
    let operator = RunPrincipal::deployment_operator();
    for caller in [&RunPrincipal::Worker, &assignee, &stale_leader] {
        assert!(matches!(
            lifecycle.end_with_entry(&end, caller, None, None).await,
            Err(RunCommandError::Authorization(
                RunAuthorizationError::Denied
            ))
        ));
    }
    let result = lifecycle
        .end_with_entry(&end, &operator, None, None)
        .await
        .unwrap();
    assert!(result.projection.is_ended());
    assert_eq!(
        lifecycle
            .end_with_entry(&end, &operator, None, None)
            .await
            .unwrap(),
        result
    );
    assert!(matches!(
        lifecycle.end_with_entry(&end, &leader, None, None).await,
        Err(RunCommandError::Ledger(LedgerError::CommandConflict))
    ));
    let other = RunCommand {
        command_id: "different-end",
        ..end
    };
    assert!(matches!(
        lifecycle
            .end_with_entry(&other, &operator, None, None)
            .await,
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
        sqlite_fixture: _sqlite_fixture,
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
    let result = lifecycle
        .end_with_entry(&end, &leader, None, None)
        .await
        .unwrap();
    assert_eq!(
        lifecycle
            .end_with_entry(&end, &leader, None, None)
            .await
            .unwrap(),
        result
    );
    assert!(matches!(
        lifecycle
            .end_with_entry(&end, &stale_leader, None, None)
            .await,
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
    let task = Task {
        id: TaskId("task".into()),
        member: member.clone(),
        summary: "Check the example".into(),
        touching: vec![],
        acceptance: vec!["The example runs".into()],
    };
    let generation = "generation";
    f.lifecycle
        .create_task_with_fenced_delivery_ordered(
            &RunCommand {
                run: &f.run,
                command_id: "assign",
                occurred_at: 2,
            },
            &f.leader,
            task,
            azami_storage::TaskOfferChecks::default(),
            |_, _| Ok((generation.into(), true)),
        )
        .await
        .unwrap();
    let delivery = DeliveryId("delivery:assign".into());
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
            .record_delivery_receipt_with_credential(
                ("another-node", None),
                &receipt(4),
                None,
                evidence(),
                None,
                || Ok(())
            )
            .await,
        Err(DeliveryReceiptError::UnknownDelivery)
    ));
    assert!(matches!(
        f.lifecycle
            .record_delivery_receipt_with_credential(
                (node, None),
                &receipt(4),
                None,
                evidence(),
                None,
                || Ok(())
            )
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
    let bind_session = || {
        f.lifecycle.bind_delivery_session_with_credential(
            (node, None),
            &bind,
            azami_formation::DeliveryBindEvidence::native(
                hook.clone(),
                Some("native-session".into()),
            ),
            false,
            Some(generation),
            || Ok(()),
        )
    };
    let bound = bind_session().await.unwrap();
    assert_eq!(bind_session().await.unwrap(), bound);
    assert!(matches!(
        f.lifecycle
            .record_delivery_receipt_with_credential(
                (node, None),
                &receipt(6),
                Some(6),
                evidence(),
                None,
                || Ok(())
            )
            .await,
        Err(DeliveryReceiptError::Ledger(
            LedgerError::DeliveryTransition(TransitionError::InvalidReceiptEvidence)
        ))
    ));
    f.storage
        .append_delivery_input_with_credential(
            &delivery,
            node,
            DeliveryInputBinding {
                generation,
                expected_session_id: &binding.session_id,
                bind_event_id: &bound,
            },
            (60_000, 60_000),
            None,
            {
                let confirm = || Ok(());
                move |_| confirm()
            },
        )
        .await
        .map(|admission| admission.map(|admission| admission.event_id))
        .unwrap()
        .expect("the fenced delivery admits input");
    let wrong_session = DeliveryReceiptEvidence::AgentHook(DeliveryHookEvidence {
        session_id: "another-session".into(),
        ..hook.clone()
    });
    assert!(matches!(
        f.lifecycle
            .record_delivery_receipt_with_credential(
                (node, None),
                &receipt(6),
                None,
                wrong_session,
                None,
                || Ok(())
            )
            .await,
        Err(DeliveryReceiptError::Ledger(
            LedgerError::DeliveryTransition(TransitionError::InvalidReceiptEvidence,)
        ))
    ));
    let first_command = receipt(7);
    let retry_command = receipt(7);
    let (first, retry) = tokio::join!(
        f.lifecycle.record_delivery_receipt_with_credential(
            (node, None),
            &first_command,
            Some(6),
            evidence(),
            None,
            || Ok(())
        ),
        f.lifecycle.record_delivery_receipt_with_credential(
            (node, None),
            &retry_command,
            Some(6),
            evidence(),
            None,
            || Ok(())
        ),
    );
    let event_id = first.unwrap();
    assert_eq!(retry.unwrap(), event_id);
    assert_eq!(
        f.lifecycle
            .record_delivery_receipt_with_credential(
                (node, None),
                &receipt(8),
                Some(6),
                evidence(),
                None,
                || Ok(())
            )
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
            .record_delivery_receipt_with_credential(
                (node, None),
                &receipt(8),
                Some(6),
                wrong_digest,
                None,
                || Ok(())
            )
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
        .record_delivery_receipt_with_credential(
            (node, None),
            &pane,
            None,
            DeliveryReceiptEvidence::PaneHandoff,
            None,
            || Ok(()),
        )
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

async fn reserved_delivery(reference: Option<&str>) -> (Fixture, TaskId, DeliveryId, String) {
    use sha2::{Digest as _, Sha256};

    let f = seated_run().await;
    let task = Task {
        id: TaskId("input-task".into()),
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
        .create_task_with_fenced_delivery_ordered(
            &command("issue-input"),
            &f.leader,
            task.clone(),
            azami_storage::TaskOfferChecks::default(),
            |_, _| Ok(("generation".into(), true)),
        )
        .await
        .unwrap();
    let delivery = DeliveryId("delivery:issue-input".into());
    let binding = f
        .lifecycle
        .bind_delivery_session_with_credential(
            ("node", None),
            &DeliveryCommand {
                delivery: &delivery,
                command_id: "bind-input",
                occurred_at: 2,
            },
            azami_formation::DeliveryBindEvidence::NativeHook {
                session_id: "session-worker".into(),
                token_digest: reference.map_or([7; 32], |value| Sha256::digest(value).into()),
                native_session_id: Some("native-session".into()),
            },
            reference.is_some(),
            Some("generation"),
            || Ok(()),
        )
        .await
        .unwrap();
    (f, task.id, delivery, binding)
}

async fn reserved_delivery_with_result(
    reference: Option<&str>,
) -> (Fixture, TaskId, DeliveryId, String) {
    let (f, task, delivery, binding) = reserved_delivery(reference).await;
    f.lifecycle
        .report_with_notification(
            &RunCommand {
                run: &f.run,
                command_id: "input-result",
                occurred_at: 2,
            },
            &f.assignee,
            &task,
            ReportId("result".into()),
            ReportKind::Result,
            "Fixture report",
        )
        .await
        .map(|(result, _)| result)
        .unwrap();
    (f, task, delivery, binding)
}

#[tokio::test]
async fn coordinator_inbox_shows_current_reports_without_confirming_input() {
    for kind in [ReportKind::Progress, ReportKind::Result] {
        let (f, task, delivery, bind) = reserved_delivery(None).await;
        f.storage
            .append_delivery_input_with_credential(
                &delivery,
                "node",
                DeliveryInputBinding {
                    generation: "generation",
                    expected_session_id: "session-worker",
                    bind_event_id: &bind,
                },
                (60_000, 60_000),
                None,
                {
                    let confirm = || Ok(());
                    move |_| confirm()
                },
            )
            .await
            .map(|admission| admission.map(|admission| admission.event_id))
            .unwrap()
            .unwrap();
        let coordinator = MemberId("leader".into());
        let read_inbox = async |open_only| {
            f.lifecycle
                .read_inbox_with_entry(&f.leader, &f.run, &coordinator, None, open_only, None)
                .await
                .unwrap()
        };
        let before = read_inbox(true).await;
        assert_eq!(
            before.entries[0].delivery_recovery[0].reason_code,
            "awaiting_input_confirmation"
        );
        f.lifecycle
            .report_with_notification(
                &RunCommand {
                    run: &f.run,
                    command_id: "report",
                    occurred_at: 3,
                },
                &f.assignee,
                &task,
                ReportId("report".into()),
                kind,
                "Fixture report",
            )
            .await
            .map(|(result, _)| result)
            .unwrap();
        for open_only in [true, false] {
            let page = read_inbox(open_only).await;
            let entry = page
                .entries
                .iter()
                .find(|entry| entry.task == task)
                .unwrap();
            assert!(entry.delivery_receipts.is_empty());
            assert_eq!(entry.delivery_recovery[0].state, "confirming_input");
            assert_eq!(
                entry.delivery_recovery[0].reason_code,
                "report_recorded_input_unconfirmed"
            );
        }
        let status = f
            .lifecycle
            .read_status_with_entry(&f.leader, &f.run, None)
            .await
            .unwrap();
        assert_eq!(
            status.delivery_recovery[0].reason_code,
            "awaiting_input_confirmation"
        );
        assert!(status.delivery_receipts.is_empty());
    }
}

#[tokio::test]
async fn a_closed_assignment_cannot_admit_its_reserved_delivery() {
    let (f, task, delivery, binding) = reserved_delivery_with_result(None).await;
    let command = |command_id| RunCommand {
        run: &f.run,
        command_id,
        occurred_at: 3,
    };
    f.lifecycle
        .close_task_with_entry(
            &command("close-input"),
            &f.leader,
            &task,
            |_, _, _, _| Ok(()),
            None,
        )
        .await
        .unwrap();
    assert!(matches!(
        f.storage
            .append_delivery_input_with_credential(
                &delivery,
                "node",
                DeliveryInputBinding {
                    generation: "generation",
                    expected_session_id: "session-worker",
                    bind_event_id: &binding,
                },
                (100, 10),
                None,
                {
                    let confirm = || Ok(());
                    move |_| confirm()
                }
            )
            .await
            .map(|admission| admission.map(|admission| admission.event_id)),
        Err(LedgerError::DeliveryTransition(TransitionError::TaskClosed))
    ));
}

#[tokio::test]
async fn one_admission_blocks_closure_and_end_until_receipt() {
    let (f, task, delivery, bind) = reserved_delivery_with_result(None).await;
    let command = |command_id| RunCommand {
        run: &f.run,
        command_id,
        occurred_at: 3,
    };
    let begin = async |generation| {
        f.storage
            .append_delivery_input_with_credential(
                &delivery,
                "node",
                DeliveryInputBinding {
                    generation,
                    expected_session_id: "session-worker",
                    bind_event_id: &bind,
                },
                (60_000, 60_000),
                None,
                |_| Ok(()),
            )
            .await
            .map(|admission| admission.map(|admission| admission.event_id))
    };
    assert!(matches!(
        begin("another-generation").await,
        Err(LedgerError::DeliveryTransition(
            TransitionError::DeliveryOfferGenerationMismatch
        ))
    ));
    let rejected = f
        .storage
        .append_delivery_input_with_credential(
            &delivery,
            "node",
            DeliveryInputBinding {
                generation: "generation",
                expected_session_id: "session-worker",
                bind_event_id: &bind,
            },
            (60_000, 60_000),
            None,
            {
                let confirm = || Err(LedgerError::WorkerDeliveryConnectionExpired);
                move |_| confirm()
            },
        )
        .await
        .map(|admission| admission.map(|admission| admission.event_id));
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
    for (error, closing) in [
        (
            f.lifecycle
                .close_task_with_entry(
                    &command("close"),
                    &f.leader,
                    &task,
                    |_, _, _, _| Ok(()),
                    None,
                )
                .await
                .unwrap_err(),
            true,
        ),
        (
            f.lifecycle
                .end_with_entry(&command("end"), &f.leader, None, None)
                .await
                .unwrap_err(),
            false,
        ),
    ] {
        assert!(matches!(
            (error, closing),
            (
                RunCommandError::Ledger(LedgerError::DeliveryTransition(
                    TransitionError::DeliveryInputLeaseActive { .. }
                )),
                true
            ) | (
                RunCommandError::Ledger(LedgerError::DeliveryTransition(
                    TransitionError::DeliveryInputUnresolved { .. }
                )),
                false
            )
        ));
    }
    let (_, expiries) = f.storage.scan_delivery_input_expiries(0).await.unwrap();
    let [candidate] = expiries.as_slice() else {
        panic!("expected the original input admission");
    };
    assert_eq!(candidate.delivery(), &delivery);
    assert!(matches!(
        f.storage
            .expire_delivery_input(candidate, |_, _, _| panic!(
                "the durable lease is still active"
            ))
            .await
            .unwrap(),
        InputExpiryOutcome::Pending
    ));
    f.lifecycle
        .record_delivery_receipt_with_credential(
            ("node", None),
            &DeliveryCommand {
                delivery: &delivery,
                command_id: "receipt",
                occurred_at: 4,
            },
            None,
            DeliveryReceiptEvidence::PaneHandoff,
            None,
            || Ok(()),
        )
        .await
        .unwrap();
    f.lifecycle
        .close_task_with_entry(
            &command("close"),
            &f.leader,
            &task,
            |_, _, _, _| Ok(()),
            None,
        )
        .await
        .unwrap();
    f.lifecycle
        .end_with_entry(&command("end"), &f.leader, None, None)
        .await
        .unwrap();
    assert!(matches!(
        begin("generation").await,
        Err(LedgerError::DeliveryTransition(TransitionError::RunEnded))
    ));
}

#[tokio::test]
async fn automatic_expiry_uses_the_original_delivery_and_records_it_once() {
    use sha2::{Digest as _, Sha256};

    let reference = "a1b2c3d4";
    let (f, _, delivery, bind) = reserved_delivery_with_result(Some(reference)).await;
    let admission = f
        .storage
        .append_delivery_input_with_credential(
            &delivery,
            "node",
            DeliveryInputBinding {
                generation: "generation",
                expected_session_id: "session-worker",
                bind_event_id: &bind,
            },
            (1, 0),
            None,
            {
                let confirm = || Ok(());
                move |_| confirm()
            },
        )
        .await
        .map(|admission| admission.map(|admission| admission.event_id))
        .unwrap()
        .unwrap();
    azami_storage::test_fixtures::backdate_fixture_input_admission(&f.storage, &admission, 60_000)
        .await
        .unwrap();
    let storage = Storage::connect(f.sqlite_fixture.as_ref().unwrap().url())
        .await
        .unwrap();
    assert_eq!(
        storage
            .delivery_for_reference(&Sha256::digest(reference).into())
            .await
            .unwrap(),
        Some(delivery.clone())
    );
    let (_, expiries) = storage.scan_delivery_input_expiries(0).await.unwrap();
    let [candidate] = expiries.as_slice() else {
        panic!("expected the original input admission");
    };
    assert_eq!(candidate.delivery(), &delivery);
    assert!(matches!(
        storage
            .expire_delivery_input(candidate, |_, deadline, now| {
                assert!(now > deadline);
                Ok(())
            })
            .await
            .unwrap(),
        InputExpiryOutcome::Finished(_)
    ));
    let events = storage.read_run_events(&f.run).await.unwrap();
    assert_eq!(
        events.iter().filter(|row| matches!(
            &row.entry.event.transition,
            RunTransition::AbandonDeliveryInput { delivery: settled, .. } if settled == &delivery
        ) && row.schema_version == 2).count(),
        1
    );
    assert!(matches!(
        storage
            .expire_delivery_input(candidate, |_, _, _| panic!(
                "settled input does not recheck the lease"
            ))
            .await
            .unwrap(),
        InputExpiryOutcome::Finished(None)
    ));
    assert_eq!(storage.read_run_events(&f.run).await.unwrap(), events);
}

#[tokio::test]
async fn end_identifies_the_unresolved_delivery_even_when_a_newer_offer_is_pending() {
    let (f, _, delivery, bind) = reserved_delivery_with_result(None).await;
    f.storage
        .append_delivery_input_with_credential(
            &delivery,
            "node",
            DeliveryInputBinding {
                generation: "generation",
                expected_session_id: "session-worker",
                bind_event_id: &bind,
            },
            (60_000, 0),
            None,
            {
                let confirm = || Ok(());
                move |_| confirm()
            },
        )
        .await
        .map(|admission| admission.map(|admission| admission.event_id))
        .unwrap()
        .unwrap();
    let command = |id| RunCommand {
        run: &f.run,
        command_id: id,
        occurred_at: 4,
    };
    f.lifecycle
        .create_task_with_fenced_delivery_ordered(
            &command("later-offer"),
            &f.leader,
            Task {
                id: TaskId("later-assignment".into()),
                member: MemberId("worker".into()),
                summary: "A later offer".into(),
                touching: vec![],
                acceptance: vec!["Result".into()],
            },
            azami_storage::TaskOfferChecks::default(),
            |_, previous| {
                if previous.is_some() {
                    return Err(azami_formation::DeliveryDeferralReason::WorkerUnavailable);
                }
                Ok(("generation".into(), false))
            },
        )
        .await
        .unwrap();
    let operator = RunPrincipal::deployment_operator();
    let status = f
        .lifecycle
        .read_status_with_entry(&operator, &f.run, None)
        .await
        .unwrap();
    assert_eq!(status.pending_deliveries, 2);
    assert!(matches!(
        f.lifecycle.end_with_entry(&command("end"), &operator, None, None).await,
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
        let (f, _, delivery, _) = reserved_delivery_with_result(None).await;
        let report = DeliveryCommand {
            delivery: &delivery,
            command_id: "deferral",
            occurred_at: 4,
        };
        f.lifecycle
            .defer_delivery_with_credential(
                ("node", None),
                &report,
                "generation",
                first,
                ((first == unroutable).then_some(expired), None),
                || Ok(()),
            )
            .await
            .map(|(event, _)| event)
            .unwrap();
        let before = f.storage.read_run_events(&f.run).await.unwrap();
        let capacity = f
            .lifecycle
            .defer_delivery_with_credential(
                ("node", None),
                &report,
                "generation",
                second,
                ((second == unroutable).then_some(expired), None),
                || Ok(()),
            )
            .await
            .map(|(event, _)| event)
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
    let (f, _, delivery, _) = reserved_delivery_with_result(None).await;
    let command = DeliveryCommand {
        delivery: &delivery,
        command_id: "capacity",
        occurred_at: 4,
    };
    let reason = DeliveryDeferralReason::WorkerAtCapacity;
    assert!(matches!(
        f.lifecycle
            .defer_delivery_with_credential(
                ("node", None),
                &command,
                "wrong",
                reason,
                (None, None),
                || Ok(())
            )
            .await
            .map(|(event, _)| event),
        Err(azami_application::DeliveryReceiptError::Ledger(
            LedgerError::DeliveryTransition(TransitionError::DeliveryOfferGenerationMismatch)
        ))
    ));
    let event = f
        .lifecycle
        .defer_delivery_with_credential(
            ("node", None),
            &command,
            "generation",
            reason,
            (None, None),
            || Ok(()),
        )
        .await
        .map(|(event, _)| event)
        .unwrap();
    assert_eq!(
        f.lifecycle
            .defer_delivery_with_credential(
                ("node", None),
                &command,
                "generation",
                reason,
                (None, None),
                || Ok(())
            )
            .await
            .map(|(event, _)| event)
            .unwrap(),
        event
    );
    assert!(matches!(
        f.lifecycle
            .defer_delivery_with_credential(
                ("node", None),
                &command,
                "wrong",
                reason,
                (None, None),
                || Ok(())
            )
            .await
            .map(|(event, _)| event),
        Err(azami_application::DeliveryReceiptError::Ledger(
            LedgerError::CommandConflict
        ))
    ));
    let status = f
        .lifecycle
        .read_status_with_entry(&f.leader, &f.run, None)
        .await
        .unwrap();
    assert_eq!(status.pending_deliveries, 0);
    assert_eq!(status.latest_delivery_deferral.unwrap().reason, reason);
    let inbox = f
        .lifecycle
        .read_inbox_with_entry(
            &f.leader,
            &f.run,
            &MemberId("leader".into()),
            None,
            false,
            None,
        )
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

    let (f, _, delivery, _) = reserved_delivery_with_result(None).await;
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
            .defer_delivery_with_credential(
                ("node", None),
                &command,
                "generation",
                reason,
                (Some(report(DeliveryNonSubmissionReason::Unavailable)), None),
                || Ok(())
            )
            .await
            .map(|(event, _)| event),
        Err(azami_application::DeliveryReceiptError::Ledger(
            LedgerError::DeliveryTransition(TransitionError::InvalidReceiptEvidence)
        ))
    ));
    let expired = report(DeliveryNonSubmissionReason::DeadlineExpired);
    f.lifecycle
        .defer_delivery_with_credential(
            ("node", None),
            &command,
            "generation",
            reason,
            (Some(expired), None),
            || Ok(()),
        )
        .await
        .map(|(event, _)| event)
        .unwrap();
    let status = f
        .lifecycle
        .read_status_with_entry(&f.leader, &f.run, None)
        .await
        .unwrap();
    assert_eq!(status.pending_deliveries, 0);
    assert_eq!(
        status.latest_delivery_deferral.unwrap().non_submission,
        Some(expired.details)
    );
}

#[tokio::test]
async fn verified_non_submission_defers_once_and_releases_closure() {
    let (f, task, delivery, bind) = reserved_delivery_with_result(None).await;
    let admission = f
        .storage
        .append_delivery_input_with_credential(
            &delivery,
            "node",
            DeliveryInputBinding {
                generation: "generation",
                expected_session_id: "session-worker",
                bind_event_id: &bind,
            },
            (60_000, 60_000),
            None,
            {
                let confirm = || Ok(());
                move |_| confirm()
            },
        )
        .await
        .map(|admission| admission.map(|admission| admission.event_id))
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
            .defer_delivery_with_credential(
                (node, None),
                &report,
                generation,
                reason,
                (
                    event.map(|id| DeliveryNonSubmissionReport {
                        admission_event_id: Some(id),
                        details,
                    }),
                    None,
                ),
                || Ok(()),
            )
            .await
            .map(|(event, _)| event)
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
            .close_task_with_entry(
                &command("close"),
                &f.leader,
                &task,
                |_, _, _, _| Ok(()),
                None
            )
            .await,
        Err(RunCommandError::Ledger(LedgerError::DeliveryTransition(
            TransitionError::DeliveryInputLeaseActive { .. }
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
        let status = f
            .lifecycle
            .read_status_with_entry(viewer, &f.run, None)
            .await
            .unwrap();
        assert_eq!(status.pending_deliveries, 0);
        assert_eq!(status.deferred_deliveries, 1);
        let notice = status.latest_delivery_deferral.unwrap();
        assert_eq!(notice.delivery, delivery);
        assert_eq!(notice.non_submission, Some(details));
        assert!(status.delivery_receipts.is_empty());
    }
    let inbox = f
        .lifecycle
        .read_inbox_with_entry(
            &f.leader,
            &f.run,
            &MemberId("leader".into()),
            None,
            false,
            None,
        )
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
        .close_task_with_entry(
            &command("close"),
            &f.leader,
            &task,
            |_, _, _, _| Ok(()),
            None,
        )
        .await
        .unwrap();
    f.lifecycle
        .end_with_entry(&command("end"), &f.leader, None, None)
        .await
        .unwrap();
    assert_eq!(
        publish("node", "generation", Some(&admission))
            .await
            .unwrap(),
        deferred
    );
}

#[tokio::test]
async fn sqlite_team_status_shows_rebound_start_receipts() {
    let current = rebound_start_receipt_count(seated_run().await, false).await;
    let late = rebound_start_receipt_count(seated_run().await, true).await;
    assert_eq!(
        [current, late],
        [1, 1],
        "rebound start Receipts in Team status"
    );
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL cluster"]
async fn postgres_team_status_shows_rebound_start_receipts() {
    let current = postgres_rebound_start_receipt_count(false).await;
    let late = postgres_rebound_start_receipt_count(true).await;
    assert_eq!(
        [current, late],
        [1, 1],
        "rebound start Receipts in Team status"
    );
}

async fn postgres_rebound_start_receipt_count(late: bool) -> usize {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    rebound_start_receipt_count(seated_run_in(database.url()).await, late).await
}

async fn rebound_start_receipt_count(f: Fixture, late: bool) -> usize {
    use azami_formation::{DeliveryHookEvidence, DeliveryReceiptStage};
    use azami_storage::{LedgerActor, MemberRebind, NewLedgerEvent, RebindAuthority};

    let RunPrincipal::Member {
        member,
        role,
        binding,
        ..
    } = &f.leader
    else {
        unreachable!("the fixture leader is a seated Member");
    };
    let command = |command_id, occurred_at| RunCommand {
        run: &f.run,
        command_id,
        occurred_at,
    };
    let task = TaskId("rebound-task".into());
    f.lifecycle
        .create_task_with_fenced_delivery_ordered(
            &command("issue-rebound-task", 2),
            &f.leader,
            Task {
                id: task.clone(),
                member: member.clone(),
                summary: "Review the fixture".into(),
                touching: vec![],
                acceptance: vec![],
            },
            azami_storage::TaskOfferChecks::default(),
            |_, _| Ok(("old-generation".into(), true)),
        )
        .await
        .unwrap();
    azami_storage::test_fixtures::seed_enrolled_worker(
        &f.storage,
        &binding.node_id,
        "http://127.0.0.1:7413",
        &[32; 32],
    )
    .await
    .unwrap();
    let authority = RebindAuthority::Owner("operator");
    let (_, previous) = f
        .storage
        .read_rebind_placement(&f.run, &authority, member)
        .await
        .unwrap();
    let destination = SeatBinding {
        session_id: "replacement-session".into(),
        ..binding.clone()
    };
    let rebound = f
        .storage
        .rebind_member_with_delivery(
            MemberRebind {
                run: &f.run,
                member,
                previous_placement: &previous,
                destination: &destination,
                binding_revision: "verified-revision",
                command_id: "rebind-task-seat",
                occurred_at: 3,
            },
            authority,
            azami_storage::RebindDelivery::Native,
            {
                let confirm = |_| async { Ok(((), Ok(()))) };
                async move |binding, _| {
                    let (guard, checked) = confirm(binding).await?;
                    Ok((guard, checked.map(|()| None)))
                }
            },
        )
        .await
        .unwrap();
    let [(continued_task, delivery)] = rebound.continued.as_slice() else {
        panic!("rebind must register one continued Task Delivery");
    };
    assert_eq!(continued_task, &task);

    for (id, transition) in [
        (
            "rebound-ready",
            RunTransition::RecordDeliveryRecovery {
                delivery: delivery.clone(),
                outcome: azami_formation::DeliveryRecoveryOutcome::Ready,
            },
        ),
        (
            "rebound-offer",
            RunTransition::ReserveFencedDeliveryOffer {
                delivery: delivery.clone(),
                generation: "new-generation".into(),
                previous_generation: None,
            },
        ),
    ] {
        f.storage
            .append_run_command(&[NewLedgerEvent {
                event_id: id.into(),
                occurred_at: 4,
                source_at: None,
                actor: LedgerActor::default(),
                node_id: Some(destination.node_id.clone()),
                command_id: Some(id.into()),
                causation_id: None,
                event: azami_formation::RunEvent {
                    run: f.run.clone(),
                    transition,
                },
            }])
            .await
            .unwrap();
    }
    let receipt_command = |command_id, occurred_at| DeliveryCommand {
        command_id,
        delivery,
        occurred_at,
    };
    let hook = DeliveryHookEvidence {
        session_id: destination.session_id.clone(),
        token_digest: [7; 32],
    };
    let bound = f
        .lifecycle
        .bind_delivery_session_with_credential(
            (&destination.node_id, None),
            &receipt_command("rebound-bind", 5),
            azami_formation::DeliveryBindEvidence::native(
                hook.clone(),
                Some(hook.session_id.clone()),
            ),
            false,
            Some("new-generation"),
            || Ok(()),
        )
        .await
        .unwrap();
    f.storage
        .append_delivery_input_with_credential(
            delivery,
            &destination.node_id,
            DeliveryInputBinding {
                generation: "new-generation",
                expected_session_id: &destination.session_id,
                bind_event_id: &bound,
            },
            (60_000, 60_000),
            None,
            {
                let confirm = || Ok(());
                move |_| confirm()
            },
        )
        .await
        .map(|admission| admission.map(|admission| admission.event_id))
        .unwrap()
        .expect("the rebound offer admits input");

    let coordinator = RunPrincipal::Member {
        run: f.run.clone(),
        member: member.clone(),
        role: role.clone(),
        binding: destination.clone(),
        placement_event: None,
    };
    if late {
        f.lifecycle
            .record_delivery_receipt_with_credential(
                (&destination.node_id, None),
                &receipt_command("rebound-received", 6),
                None,
                DeliveryReceiptEvidence::PaneHandoff,
                None,
                || Ok(()),
            )
            .await
            .unwrap();
        f.lifecycle
            .report_with_notification(
                &command("result", 7),
                &coordinator,
                &task,
                ReportId("result".into()),
                ReportKind::Result,
                "Fixture report",
            )
            .await
            .map(|(result, _)| result)
            .unwrap();
        f.lifecycle
            .close_task_with_entry(
                &command("close-task", 8),
                &coordinator,
                &task,
                |_, _, _, _| Ok(()),
                None,
            )
            .await
            .unwrap();
        f.lifecycle
            .end_with_entry(&command("end-team", 9), &coordinator, None, None)
            .await
            .unwrap();
    }
    let receipt_id = f
        .lifecycle
        .record_delivery_receipt_with_credential(
            (&destination.node_id, None),
            &receipt_command("rebound-turn-start", 10),
            None,
            DeliveryReceiptEvidence::AgentHook(hook),
            None,
            || Ok(()),
        )
        .await
        .unwrap();
    let status = f
        .lifecycle
        .read_status_with_entry(&coordinator, &f.run, None)
        .await
        .unwrap();
    assert_eq!(status.ended, late);
    let count = status
        .delivery_receipts
        .iter()
        .filter(|entry| {
            entry.delivery == *delivery
                && entry.receipt.stage == DeliveryReceiptStage::TurnStarted
                && entry.receipt.event_id == receipt_id
                && entry.receipt.after_run_end == late
        })
        .count();
    if late {
        assert!(
            status
                .delivery_receipts
                .iter()
                .all(|entry| entry.receipt.after_run_end)
        );
    }
    azami_storage::test_fixtures::close_pool(&f.storage).await;
    if let Some(sqlite) = f.sqlite_fixture {
        sqlite.close().unwrap();
    }
    count
}

#[tokio::test]
async fn late_evidence_is_read_only_and_does_not_change_command_replays() {
    let (f, task, delivery, bind) = reserved_delivery_with_result(None).await;
    let command = |command_id| RunCommand {
        run: &f.run,
        command_id,
        occurred_at: 4,
    };
    let operator = RunPrincipal::deployment_operator();
    let (_, expiries) = f.storage.scan_delivery_input_expiries(0).await.unwrap();
    assert!(
        expiries.is_empty(),
        "an offer without input admission cannot expire"
    );
    f.lifecycle
        .close_task_with_entry(
            &command("close"),
            &f.leader,
            &task,
            |_, _, _, _| Ok(()),
            None,
        )
        .await
        .unwrap();
    let canceled = TaskId("canceled-work".into());
    let cancellation_reason = "The remaining work was withdrawn";
    f.lifecycle
        .create_task_with_fenced_delivery_ordered(
            &command("issue-canceled-work"),
            &f.leader,
            Task {
                id: canceled.clone(),
                member: MemberId("worker".into()),
                summary: "Review the remaining work".into(),
                touching: vec![],
                acceptance: vec!["Record findings".into()],
            },
            azami_storage::TaskOfferChecks::default(),
            |_, previous| {
                if previous.is_some() {
                    return Err(azami_formation::DeliveryDeferralReason::WorkerUnavailable);
                }
                Ok(("generation".into(), false))
            },
        )
        .await
        .unwrap();
    f.lifecycle
        .cancel_task_with_entry(
            &command("cancel-work"),
            &f.leader,
            canceled.clone(),
            cancellation_reason.into(),
            None,
        )
        .await
        .unwrap();
    f.lifecycle
        .end_with_entry(&command("end"), &operator, None, None)
        .await
        .unwrap();
    assert_eq!(
        f.storage
            .append_delivery_input_with_credential(
                &delivery,
                "node",
                DeliveryInputBinding {
                    generation: "generation",
                    expected_session_id: "session-worker",
                    bind_event_id: &bind,
                },
                (100, 10),
                None,
                {
                    let confirm = || Ok(());
                    move |_| confirm()
                }
            )
            .await
            .map(|admission| admission.map(|admission| admission.event_id)),
        Err(LedgerError::DeliveryTransition(TransitionError::RunEnded))
    );
    assert!(
        f.lifecycle
            .read_status_with_entry(&f.leader, &f.run, None)
            .await
            .is_err()
    );
    let receipt = f
        .lifecycle
        .record_delivery_receipt_with_credential(
            ("node", None),
            &DeliveryCommand {
                delivery: &delivery,
                command_id: "late",
                occurred_at: 5,
            },
            None,
            DeliveryReceiptEvidence::PaneHandoff,
            None,
            || Ok(()),
        )
        .await
        .unwrap();
    f.lifecycle
        .report_with_notification(
            &command("input-result"),
            &f.assignee,
            &task,
            ReportId("result".into()),
            ReportKind::Result,
            "Fixture report",
        )
        .await
        .map(|(result, _)| result)
        .unwrap();
    f.lifecycle
        .create_task_with_fenced_delivery_ordered(
            &command("issue-input"),
            &f.leader,
            Task {
                id: task.clone(),
                member: MemberId("worker".into()),
                summary: "Run the example".into(),
                touching: vec![],
                acceptance: vec!["The example runs".into()],
            },
            azami_storage::TaskOfferChecks::default(),
            |_, _| panic!("a recorded Assignment must not be dispatched again"),
        )
        .await
        .unwrap();
    for reader in [&operator, &f.leader] {
        let status = f
            .lifecycle
            .read_status_with_entry(reader, &f.run, None)
            .await
            .unwrap();
        assert!(status.ended);
        assert_eq!(status.delivery_receipts.len(), 1);
        assert_eq!(status.delivery_receipts[0].receipt.event_id, receipt);
        assert!(status.delivery_receipts[0].receipt.after_run_end);
    }
    let status = f
        .lifecycle
        .read_status_with_entry(&operator, &f.run, None)
        .await
        .unwrap();
    assert_eq!(status.canceled_tasks, 1);
    let notice = status.latest_task_cancellation.unwrap();
    assert_eq!(notice.task, canceled);
    assert_eq!(notice.reason, cancellation_reason);
    let status = f
        .lifecycle
        .read_status_with_entry(&f.leader, &f.run, None)
        .await
        .unwrap();
    assert_eq!(status.canceled_tasks, 0);
    assert!(status.latest_task_cancellation.is_none());
    assert_eq!(status.member_overview.scope, "none");
    assert!(status.member_overview.members.is_empty());

    assert!(
        f.lifecycle
            .read_status_with_entry(&f.assignee, &f.run, None)
            .await
            .is_err()
    );
    assert!(
        f.lifecycle
            .read_inbox_with_entry(
                &f.leader,
                &f.run,
                &MemberId("leader".into()),
                None,
                false,
                None
            )
            .await
            .is_err()
    );
}

#[tokio::test]
async fn sqlite_task_list_cursor_is_scoped_to_seat_and_view() {
    task_list_cursor_is_scoped_to_seat_and_view(seated_run().await).await;
}

#[tokio::test]
#[ignore = "requires a dedicated disposable PostgreSQL database supplied by CI"]
async fn postgres_task_list_cursor_is_scoped_to_seat_and_view() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    task_list_cursor_is_scoped_to_seat_and_view(seated_run_in(database.url()).await).await;
}

async fn task_list_cursor_is_scoped_to_seat_and_view(f: Fixture) {
    let worker = MemberId("worker".into());
    let leader = MemberId("leader".into());
    for index in 0..52 {
        let command_id = format!("cursor-task-{index}");
        let task = TaskId(command_id.clone());
        let command = RunCommand {
            run: &f.run,
            command_id: &command_id,
            occurred_at: 2,
        };
        f.lifecycle
            .create_task(
                &command,
                &f.leader,
                Task {
                    id: task.clone(),
                    member: if index == 0 {
                        worker.clone()
                    } else {
                        leader.clone()
                    },
                    summary: "Cursor fixture".into(),
                    touching: vec![],
                    acceptance: vec!["Read the cancellation".into()],
                },
            )
            .await
            .unwrap();
        if index == 0 {
            f.lifecycle
                .cancel_task_with_entry(
                    &RunCommand {
                        command_id: "cursor-cancel",
                        ..command
                    },
                    &f.leader,
                    task,
                    "Fixture canceled".into(),
                    None,
                )
                .await
                .unwrap();
        }
    }
    let first = f
        .lifecycle
        .read_inbox_with_entry(&f.assignee, &f.run, &worker, None, false, None)
        .await
        .unwrap();
    assert!(
        first
            .entries
            .iter()
            .any(|entry| entry.kind == azami_application::InboxKind::TaskCanceled)
    );
    let foreign = f
        .lifecycle
        .read_inbox_with_entry(&f.leader, &f.run, &leader, None, false, None)
        .await
        .unwrap()
        .next_cursor()
        .unwrap();
    let next = f
        .lifecycle
        .read_inbox_with_entry(&f.leader, &f.run, &leader, Some(&foreign), false, None)
        .await
        .unwrap();
    assert!(
        !next.entries.is_empty(),
        "a cursor advances on its original seat"
    );
    let reused = f
        .lifecycle
        .read_inbox_with_entry(&f.assignee, &f.run, &worker, Some(&foreign), false, None)
        .await;
    assert!(
        matches!(reused, Err(ReadRunError::InvalidCursor)),
        "foreign cursor was accepted: {reused:?}"
    );

    let open = f
        .lifecycle
        .read_inbox_with_entry(&f.leader, &f.run, &leader, None, true, None)
        .await
        .unwrap();
    let open_cursor = open.next_cursor().unwrap();
    for (cursor, open_only) in [(&open_cursor, false), (&foreign, true)] {
        let switched = f
            .lifecycle
            .read_inbox_with_entry(&f.leader, &f.run, &leader, Some(cursor), open_only, None)
            .await;
        assert!(matches!(switched, Err(ReadRunError::InvalidCursor)));
    }
    let open_next = f
        .lifecycle
        .read_inbox_with_entry(&f.leader, &f.run, &leader, Some(&open_cursor), true, None)
        .await
        .unwrap();
    assert_eq!(open_next.entries.len(), 1);
    assert_eq!(open_next.entries[0].task, TaskId("cursor-task-51".into()));
}

#[tokio::test]
async fn task_list_cursor_tracks_team_and_seat_placement() {
    let f = seated_run().await;
    let member = MemberId("worker".into());
    let original = f.lifecycle.load_run(&f.run).await.unwrap().unwrap();
    let binding = original.seat_binding(&member).unwrap().clone();
    let role = original.member_role(&member).unwrap().clone();
    let team = RunId("other-team".into());
    let spare = RoleId("spare".into());
    let actor = SeatingActor::Operator {
        operator_id: "operator".into(),
    };
    f.lifecycle.start_with_seating(
        &SeatingCommand { run: &team, command_id: "start-other-team", occurred_at: 3, actor: &actor },
        InitialSeating {
            start: RunStart {
                definition: FormationDefinition::from_toml(
                    "version = 1\nid = 'team'\ncoordinator = 'coordinator'\n[[roles]]\nid = 'coordinator'\n[[roles]]\nid = 'contributor'\n[[roles]]\nid = 'spare'\n",
                ).unwrap(),
                ..original.start_facts().clone()
            },
            operator_id: "operator".into(),
            communication_tag: None,
            source_run: None,
            seats: vec![
                SeatingChange::Add {
                    role: RoleId("coordinator".into()),
                    member: MemberId("lead-other".into()),
                    binding: SeatBinding {
                        window_id: None,
                        node_id: "node".into(), pane_id: "other-pane".into(), session_id: "other-session".into(),
                    },
                },
                SeatingChange::Add { role: role.clone(), member: member.clone(), binding: binding.clone() },
            ],
        },
        |_| true,
    ).await.unwrap();

    let operator = RunPrincipal::deployment_operator();
    let principal = |run: &RunId, role: &RoleId| RunPrincipal::Member {
        placement_event: None,
        run: run.clone(),
        role: role.clone(),
        member: member.clone(),
        binding: binding.clone(),
    };
    let coordinator = RunPrincipal::Member {
        placement_event: None,
        run: team.clone(),
        role: RoleId("coordinator".into()),
        member: MemberId("lead-other".into()),
        binding: SeatBinding {
            window_id: None,
            node_id: "node".into(),
            pane_id: "other-pane".into(),
            session_id: "other-session".into(),
        },
    };
    let task = TaskId("cursor-reseat-task".into());
    let command = RunCommand {
        run: &team,
        command_id: "issue-before-reseat",
        occurred_at: 4,
    };
    f.lifecycle
        .create_task(
            &command,
            &coordinator,
            Task {
                id: task.clone(),
                member: member.clone(),
                summary: "Seat cursor fixture".into(),
                touching: vec![],
                acceptance: vec!["Read the cancellation".into()],
            },
        )
        .await
        .unwrap();
    f.lifecycle
        .cancel_task_with_entry(
            &RunCommand {
                command_id: "cancel-before-reseat",
                ..command
            },
            &operator,
            task,
            "Canceled before the seat moved".into(),
            None,
        )
        .await
        .unwrap();

    let page = f
        .lifecycle
        .read_inbox_with_entry(&principal(&team, &role), &team, &member, None, false, None)
        .await
        .unwrap();
    let cursor = page.cursor_after(page.entries[0].sequence);
    assert!(matches!(
        f.lifecycle
            .read_inbox_with_entry(
                &principal(&f.run, &role),
                &f.run,
                &member,
                Some(&cursor),
                false,
                None
            )
            .await,
        Err(ReadRunError::InvalidCursor)
    ));
    let movement = [SeatingChange::Reseat {
        source: role,
        destination: spare.clone(),
        member: member.clone(),
        binding: binding.clone(),
    }];
    let revision = f
        .lifecycle
        .load_run(&team)
        .await
        .unwrap()
        .unwrap()
        .seating_revision(&movement);
    f.lifecycle
        .seat_with_admission(
            &RunCommand {
                command_id: "move-worker",
                ..command
            },
            &operator,
            &revision,
            &movement,
            None,
            azami_storage::SeatingAdmission::new(|_| true),
        )
        .await
        .unwrap();
    let new_seat = principal(&team, &spare);
    assert!(matches!(
        f.lifecycle
            .read_inbox_with_entry(&new_seat, &team, &member, Some(&cursor), false, None)
            .await,
        Err(ReadRunError::InvalidCursor)
    ));
    let restarted = f
        .lifecycle
        .read_inbox_with_entry(&new_seat, &team, &member, None, false, None)
        .await
        .unwrap();
    assert!(
        restarted
            .entries
            .iter()
            .any(|entry| entry.kind == azami_application::InboxKind::TaskCanceled)
    );
}

#[tokio::test]
async fn task_list_rejects_the_previous_placement_cursor_after_rebind() {
    let f = seated_run().await;
    let RunPrincipal::Member {
        run,
        member,
        role,
        binding,
        ..
    } = &f.leader
    else {
        unreachable!("the fixture leader is a seated Member");
    };
    for id in ["first", "second"] {
        f.lifecycle
            .create_task(
                &RunCommand {
                    run,
                    command_id: id,
                    occurred_at: 2,
                },
                &f.leader,
                Task {
                    id: TaskId(id.into()),
                    member: member.clone(),
                    summary: "Review the change".into(),
                    touching: vec![],
                    acceptance: vec!["Record the result".into()],
                },
            )
            .await
            .unwrap();
    }
    let history = f
        .lifecycle
        .read_inbox_with_entry(&f.leader, run, member, None, false, None)
        .await
        .unwrap();
    let cursor = history.cursor_after(history.entries[0].sequence);
    let continuation = f
        .lifecycle
        .read_inbox_with_entry(&f.leader, run, member, Some(&cursor), false, None)
        .await
        .unwrap();
    assert_eq!(continuation.entries.len(), 1);
    assert_eq!(continuation.entries[0].task.0, "second");

    let origin = "http://127.0.0.1:7413";
    azami_storage::test_fixtures::seed_enrolled_worker(
        &f.storage,
        &binding.node_id,
        origin,
        &[32; 32],
    )
    .await
    .unwrap();
    let authority = azami_storage::RebindAuthority::Owner("operator");
    let (_, previous) = f
        .storage
        .read_rebind_placement(run, &authority, member)
        .await
        .unwrap();
    let destination = SeatBinding {
        session_id: "replacement-session".into(),
        ..binding.clone()
    };
    f.storage
        .rebind_member_with_delivery(
            azami_storage::MemberRebind {
                run,
                member,
                previous_placement: &previous,
                destination: &destination,
                binding_revision: "verified-revision",
                command_id: "rebind",
                occurred_at: 3,
            },
            authority,
            azami_storage::RebindDelivery::Native,
            {
                let confirm = |_| async { Ok(((), Ok(()))) };
                async move |binding, _| {
                    let (guard, checked) = confirm(binding).await?;
                    Ok((guard, checked.map(|()| None)))
                }
            },
        )
        .await
        .unwrap();
    let rebound = RunPrincipal::Member {
        run: run.clone(),
        member: member.clone(),
        role: role.clone(),
        binding: destination,
        placement_event: None,
    };
    let restarted = f
        .lifecycle
        .read_inbox_with_entry(&rebound, run, member, None, false, None)
        .await
        .unwrap();
    assert_eq!(restarted.entries.len(), 2);
    let stale = f
        .lifecycle
        .read_inbox_with_entry(&rebound, run, member, Some(&cursor), false, None)
        .await;
    assert!(matches!(stale, Err(ReadRunError::InvalidCursor)));
}
