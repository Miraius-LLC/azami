use std::sync::Arc;

use azami_application::{
    DeliveryCommand, DeliveryReceiptError, DeliveryReceiptEvidence, InboxPage, InitialSeating,
    LoadRunError, ReadRunError, RunAuthorizationError, RunCommand, RunCommandError, RunLifecycle,
    RunPrincipal, RunStatus, SeatingCommand,
};
use azami_formation::{
    DeliveryBindEvidence, DeliveryDeferralReason, DeliveryHookEvidence, DeliveryId,
    DeliveryInputBinding, DeliveryNonSubmissionReport, FormationDefinition, MemberId, ReportId,
    ReportKind, RoleId, RunId, RunStart, RunTransition, SeatBinding, SeatingActor, SeatingChange,
    Task, TaskId, TransitionError,
};
use azami_storage::{
    InputExpiryOutcome, LedgerCommandResult, LedgerError, MemberRebind, MigrationMode,
    RebindAuthority, RebindDelivery, RebindOutcome, SeatingAdmission, Storage, TaskOfferChecks,
};

trait AsLifecycle {
    fn as_lifecycle(&self) -> &RunLifecycle;
}

impl AsLifecycle for RunLifecycle {
    fn as_lifecycle(&self) -> &RunLifecycle {
        self
    }
}

trait TestLifecycleExt: AsLifecycle {
    async fn bind_delivery_session_for_offer(
        &self,
        node_id: &str,
        command: &DeliveryCommand<'_>,
        evidence: DeliveryHookEvidence,
        native_session_id: Option<String>,
        generation: Option<&str>,
        confirm_connection: impl FnOnce() -> Result<(), LedgerError> + Send,
    ) -> Result<String, DeliveryReceiptError> {
        self.as_lifecycle()
            .bind_delivery_session_with_credential(
                (node_id, None),
                command,
                DeliveryBindEvidence::native(evidence, native_session_id),
                false,
                generation,
                confirm_connection,
            )
            .await
    }

    async fn record_delivery_receipt(
        &self,
        node_id: &str,
        command: &DeliveryCommand<'_>,
        source_at: Option<i64>,
        evidence: DeliveryReceiptEvidence<'_>,
    ) -> Result<String, DeliveryReceiptError> {
        self.as_lifecycle()
            .record_delivery_receipt_with_credential(
                (node_id, None),
                command,
                source_at,
                evidence,
                None,
                || Ok(()),
            )
            .await
    }

    async fn defer_delivery(
        &self,
        node_id: &str,
        command: &DeliveryCommand<'_>,
        generation: &str,
        reason: DeliveryDeferralReason,
        non_submission: Option<DeliveryNonSubmissionReport<'_>>,
    ) -> Result<String, DeliveryReceiptError> {
        self.as_lifecycle()
            .defer_delivery_with_credential(
                (node_id, None),
                command,
                generation,
                reason,
                (non_submission, None, None),
                || Ok(()),
            )
            .await
            .map(|(event, _)| event)
    }

    async fn create_task_with_delivery(
        &self,
        command: &RunCommand<'_>,
        principal: &RunPrincipal,
        task: Task,
        mut reserve: impl FnMut(&SeatBinding) -> Result<String, DeliveryDeferralReason> + Send,
    ) -> Result<LedgerCommandResult, RunCommandError> {
        self.create_task_with_fenced_delivery(command, principal, task, |destination, previous| {
            if previous.is_some() {
                return Err(DeliveryDeferralReason::WorkerUnavailable);
            }
            reserve(destination).map(|generation| (generation, false))
        })
        .await
    }

    async fn create_task_with_fenced_delivery(
        &self,
        command: &RunCommand<'_>,
        principal: &RunPrincipal,
        task: Task,
        reserve: impl FnMut(
            &SeatBinding,
            Option<&str>,
        ) -> Result<(String, bool), DeliveryDeferralReason>
        + Send,
    ) -> Result<LedgerCommandResult, RunCommandError> {
        self.as_lifecycle()
            .create_task_with_fenced_delivery_ordered(
                command,
                principal,
                task,
                TaskOfferChecks::default(),
                reserve,
            )
            .await
    }

    async fn report_with_body(
        &self,
        command: &RunCommand<'_>,
        principal: &RunPrincipal,
        task: &TaskId,
        id: ReportId,
        kind: ReportKind,
        body: &str,
    ) -> Result<LedgerCommandResult, RunCommandError> {
        self.as_lifecycle()
            .report_with_notification(command, principal, task, id, kind, body)
            .await
            .map(|(result, _)| result)
    }

    async fn close_task(
        &self,
        command: &RunCommand<'_>,
        principal: &RunPrincipal,
        task: &TaskId,
        confirm_lease: impl Fn(&DeliveryId, i64, i64, i64) -> Result<(), LedgerError> + Sync,
    ) -> Result<LedgerCommandResult, RunCommandError> {
        self.as_lifecycle()
            .close_task_with_entry(command, principal, task, confirm_lease, None)
            .await
    }

    async fn cancel_task(
        &self,
        command: &RunCommand<'_>,
        principal: &RunPrincipal,
        task: TaskId,
        reason: String,
    ) -> Result<LedgerCommandResult, RunCommandError> {
        self.as_lifecycle()
            .cancel_task_with_entry(command, principal, task, reason, None)
            .await
    }

    async fn seat(
        &self,
        command: &RunCommand<'_>,
        principal: &RunPrincipal,
        revision: &[usize],
        changes: &[SeatingChange],
        intent_digest: Option<[u8; 32]>,
        binding_is_current: impl FnMut(&SeatBinding) -> bool + Send,
    ) -> Result<LedgerCommandResult, RunCommandError> {
        self.as_lifecycle()
            .seat_with_admission(
                command,
                principal,
                revision,
                changes,
                intent_digest,
                SeatingAdmission::new(binding_is_current),
            )
            .await
    }

    async fn end(
        &self,
        command: &RunCommand<'_>,
        principal: &RunPrincipal,
    ) -> Result<LedgerCommandResult, RunCommandError> {
        self.as_lifecycle()
            .end_with_entry(command, principal, None, None)
            .await
    }

    async fn read_status(
        &self,
        principal: &RunPrincipal,
        id: &RunId,
    ) -> Result<RunStatus, ReadRunError> {
        self.as_lifecycle()
            .read_status_with_entry(principal, id, None)
            .await
    }

    async fn read_inbox(
        &self,
        principal: &RunPrincipal,
        id: &RunId,
        recipient: &MemberId,
        cursor: Option<&str>,
    ) -> Result<InboxPage, ReadRunError> {
        self.as_lifecycle()
            .read_inbox_with_entry(principal, id, recipient, cursor, false, None)
            .await
    }
}

impl TestLifecycleExt for RunLifecycle {}

trait AsStorage {
    fn as_storage(&self) -> &Storage;
}

impl AsStorage for Storage {
    fn as_storage(&self) -> &Storage {
        self
    }
}

trait TestStorageExt: AsStorage {
    async fn append_task_fenced_delivery(
        &self,
        entry: &azami_storage::NewLedgerEvent,
        expected: &SeatBinding,
        reserve: impl FnMut(
            &SeatBinding,
            Option<&str>,
        ) -> Result<(String, bool), DeliveryDeferralReason>
        + Send,
    ) -> Result<LedgerCommandResult, LedgerError> {
        self.as_storage()
            .append_task_fenced_delivery_ordered(
                entry,
                expected,
                TaskOfferChecks::default(),
                reserve,
            )
            .await
    }

    async fn append_delivery_input_admission(
        &self,
        delivery: &DeliveryId,
        node: &str,
        binding: DeliveryInputBinding<'_>,
        timing: (i64, i64),
        confirm_connection: impl FnOnce() -> Result<(), LedgerError> + Send,
    ) -> Result<Option<String>, LedgerError> {
        self.as_storage()
            .append_delivery_input_with_credential(delivery, node, binding, timing, None, |_| {
                confirm_connection()
            })
            .await
            .map(|admission| admission.map(|admission| admission.event_id))
    }

    async fn rebind_member<G: Send + 'static>(
        &self,
        request: MemberRebind<'_>,
        authority: RebindAuthority<'_>,
        confirm: impl AsyncFnOnce(SeatBinding) -> Result<(G, Result<(), LedgerError>), LedgerError>,
    ) -> Result<RebindOutcome, LedgerError> {
        self.as_storage()
            .rebind_member_with_delivery(
                request,
                authority,
                RebindDelivery::Native,
                async |binding, _| {
                    let (guard, checked) = confirm(binding).await?;
                    Ok((guard, checked.map(|()| None)))
                },
            )
            .await
    }
}

impl TestStorageExt for Storage {}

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
    let principal = |member: &MemberId, role: &RoleId, binding: SeatBinding| RunPrincipal {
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
        let status = f.lifecycle.read_status(&f.leader, &f.run).await.unwrap();
        assert_eq!(status.pending_deliveries, 1);
        let pending = status.latest_pending_delivery.unwrap();
        assert_eq!(pending.delivery.0, "delivery:assign");
        assert_eq!(pending.task.0, "task");

        let inbox = f
            .lifecycle
            .read_inbox(&f.leader, &f.run, &MemberId("leader".into()), None)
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
        .create_task_with_fenced_delivery(&command, &f.leader, task.clone(), |_, old| {
            assert_eq!(old, None);
            Ok(("old".into(), true))
        })
        .await
        .unwrap();
    assert_pending_notice(&f).await;

    let replay = f
        .lifecycle
        .create_task_with_fenced_delivery(&command, &f.leader, task.clone(), |_, old| {
            assert_eq!(old, Some("old"));
            Ok(("new".into(), true))
        })
        .await
        .unwrap();
    assert_eq!(replay.sequences, issued.sequences);
    assert_pending_notice(&f).await;

    f.lifecycle
        .create_task_with_fenced_delivery(&command, &f.leader, task, |_, old| {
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
    let member = MemberId("worker".into());

    for (id, recipient, reason) in [
        ("worker-task", "worker", "Work withdrawn"),
        ("lead-task", "leader", "Coordinator-only work withdrawn"),
    ] {
        let task = TaskId(id.into());
        let assigned = f
            .lifecycle
            .create_task_with_delivery(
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
                |_| Ok("original".into()),
            )
            .await
            .unwrap();
        f.lifecycle
            .cancel_task(
                &RunCommand {
                    run: &f.run,
                    command_id: &format!("cancel-{id}"),
                    occurred_at: 3,
                },
                &f.leader,
                task,
                reason.into(),
            )
            .await
            .unwrap();
        let after = *assigned.sequences.last().unwrap();
        if recipient == "worker" {
            let first = f
                .lifecycle
                .read_inbox(&f.assignee, &f.run, &member, None)
                .await
                .unwrap();
            let page = f
                .lifecycle
                .read_inbox(
                    &f.assignee,
                    &f.run,
                    &member,
                    Some(&first.cursor_after(after)),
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

    for (principal, count, expected) in
        [(&f.leader, 2, "lead-task"), (&f.assignee, 1, "worker-task")]
    {
        let status = f.lifecycle.read_status(principal, &f.run).await.unwrap();
        assert_eq!(status.canceled_tasks, count);
        assert_eq!(status.latest_task_cancellation.unwrap().task.0, expected);
    }
    let inbox = f
        .lifecycle
        .read_inbox(&f.assignee, &f.run, &member, None)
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
        .read_inbox(&f.leader, &f.run, &MemberId("leader".into()), None)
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
        .create_task_with_delivery(
            &command("issue-transfer", 2),
            &f.leader,
            Task {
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
        tasks: vec![task.clone()],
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
        .cancel_task(
            &command("cancel-transfer", 4),
            &f.leader,
            task.clone(),
            reason.into(),
        )
        .await
        .unwrap();

    let principal = RunPrincipal {
        placement_event: None,
        run: f.run.clone(),
        member: successor.clone(),
        role,
        binding,
    };
    let inbox = f
        .lifecycle
        .read_inbox(&principal, &f.run, &successor, None)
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
        .read_inbox(
            &principal,
            &f.run,
            &successor,
            Some(&inbox.cursor_after(after)),
        )
        .await
        .unwrap();
    assert_eq!(update.entries, inbox.entries[1..]);
    let former_recipient = f
        .lifecycle
        .read_inbox(&f.assignee, &f.run, &recipient, None)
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
        .create_task_with_delivery(&command, &f.leader, task.clone(), |_| Ok("old".into()))
        .await
        .unwrap();
    let replay = f
        .lifecycle
        .create_task_with_fenced_delivery(&command, &f.leader, task, |_, _| {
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
            .create_task_with_fenced_delivery(&command, &f.leader, task, |_, previous| {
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
        let caller = &f.leader.binding;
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
            let mut reoffer = Box::pin(f.storage.append_task_fenced_delivery(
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
                    .append_task_fenced_delivery(&original, &caller, move |_, previous| {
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
        .create_task_with_delivery(&command("assign"), &fixture.leader, task("task"), |_| {
            Err(DeliveryDeferralReason::WorkerUnavailable)
        })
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
        .create_task_with_delivery(&command("assign"), &fixture.leader, task("task"), |_| {
            panic!("must not reserve again")
        })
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
            .create_task_with_delivery(
                &command("new"),
                &fixture.leader,
                changed.clone(),
                |_| panic!("must not reserve an absent seat"),
            )
            .await,
        Err(RunCommandError::TargetNotSeated)
    ));
    assert!(matches!(
        fixture
            .lifecycle
            .create_task_with_delivery(&command("assign"), &fixture.leader, changed, |_| panic!(
                "must not reserve conflicting input"
            ),)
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
        .create_task_with_delivery(&create_task, &fixture.leader, task, |binding| {
            assert_eq!(binding.pane_id, "pane-worker");
            assert_eq!(binding.session_id, "session-worker");
            Ok("first-generation".into())
        })
        .await
        .unwrap();

    let status = fixture
        .lifecycle
        .read_status(&fixture.leader, &fixture.run)
        .await
        .unwrap();
    assert_eq!(status.pending_deliveries, 1);
    assert_eq!(
        status.latest_pending_delivery.unwrap().delivery.0,
        "delivery:assign"
    );
    let history = fixture
        .lifecycle
        .read_inbox(
            &fixture.leader,
            &fixture.run,
            &MemberId("leader".into()),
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
        .read_status(&fixture.leader, &fixture.run)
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
    let RunPrincipal {
        member, binding, ..
    } = &assignee;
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
    for caller in [&assignee, &stale_leader] {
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
    for caller in [&assignee, &stale_leader] {
        assert!(matches!(
            lifecycle
                .close_task(&close, caller, &task.id, |_, _, _, _| Ok(()))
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
            .close_task(&wrong_run, &leader, &task.id, |_, _, _, _| Ok(()))
            .await,
        Err(RunCommandError::Authorization(
            RunAuthorizationError::Denied
        ))
    ));
    assert!(matches!(
        lifecycle
            .close_task(&close, &leader, &task.id, |_, _, _, _| Ok(()))
            .await,
        Err(RunCommandError::Ledger(LedgerError::TaskClosure(
            azami_formation::TransitionError::ResultRequired
        )))
    ));
    lifecycle
        .report_with_body(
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
        .unwrap();
    assert!(matches!(
        lifecycle
            .close_task(&close, &leader, &task.id, |_, _, _, _| Ok(()))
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
            .report_with_body(
                &report,
                &leader,
                &task.id,
                report_id.clone(),
                ReportKind::Result,
                "Fixture report"
            )
            .await,
        Err(RunCommandError::Authorization(
            RunAuthorizationError::Denied
        ))
    ));
    let reported = lifecycle
        .report_with_body(
            &report,
            &assignee,
            &task.id,
            report_id.clone(),
            ReportKind::Result,
            "Fixture report",
        )
        .await
        .unwrap();
    assert_eq!(
        lifecycle
            .report_with_body(
                &report,
                &assignee,
                &task.id,
                report_id.clone(),
                ReportKind::Result,
                "Fixture report"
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
        .close_task(&close, &leader, &task.id, |_, _, _, _| Ok(()))
        .await
        .unwrap();
    assert!(settled.projection.task(&task.id).unwrap().is_closed());
    let retry = RunCommand {
        occurred_at: 6,
        ..close
    };
    assert_eq!(
        lifecycle
            .close_task(&retry, &leader, &task.id, |_, _, _, _| Ok(()))
            .await
            .unwrap(),
        settled
    );
    assert!(matches!(
        lifecycle
            .close_task(&retry, &assignee, &task.id, |_, _, _, _| Ok(()))
            .await,
        Err(RunCommandError::Authorization(
            RunAuthorizationError::Denied
        ))
    ));
    assert!(matches!(
        lifecycle
            .close_task(
                &retry,
                &leader,
                &TaskId("different".into()),
                |_, _, _, _| Ok(())
            )
            .await,
        Err(RunCommandError::Ledger(LedgerError::CommandConflict))
    ));
    let new_close = RunCommand {
        command_id: "new-close",
        ..retry
    };
    let rejected = lifecycle
        .close_task(&new_close, &leader, &task.id, |_, _, _, _| Ok(()))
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
    let stale_binding = &stale_leader.binding;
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
                .close_task(command, &leader, &task.id, |_, _, _, _| Ok(()))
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
        .report_with_body(
            &report,
            &assignee,
            &task.id,
            report_id.clone(),
            ReportKind::Result,
            "Fixture report",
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
        .report_with_body(
            &report,
            &assignee,
            &task.id,
            ReportId("different-result".into()),
            ReportKind::Result,
            "Fixture report",
        )
        .await;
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
    for caller in [&assignee, &stale_leader] {
        assert!(matches!(
            lifecycle.end(&end, caller).await,
            Err(RunCommandError::Authorization(
                RunAuthorizationError::Denied
            ))
        ));
    }
    let result = lifecycle.end(&end, &leader).await.unwrap();
    assert!(result.projection.is_ended());
    assert_eq!(lifecycle.end(&end, &leader).await.unwrap(), result);
    assert!(matches!(
        lifecycle
            .create_task(
                &end,
                &leader,
                Task {
                    id: TaskId("conflicting-task".into()),
                    member: assignee.member.clone(),
                    summary: "Conflicting command".into(),
                    touching: vec![],
                    acceptance: vec!["Rejected".into()],
                },
            )
            .await,
        Err(RunCommandError::Ledger(LedgerError::CommandConflict))
    ));
    let other = RunCommand {
        command_id: "different-end",
        ..end
    };
    assert!(matches!(
        lifecycle.end(&other, &leader).await,
        Err(RunCommandError::Authorization(
            RunAuthorizationError::RunEnded
        ))
    ));
    let events = storage.read_run_events(&run).await.unwrap();
    assert_eq!(events.len(), initial_event_count + 1);
    assert_eq!(
        events.last().unwrap().seating_actor,
        Some(SeatingActor::Member {
            member: leader.member.clone(),
            role: leader.role.clone(),
            session_id: leader.binding.session_id.clone(),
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
    let RunPrincipal {
        member,
        role,
        binding,
        ..
    } = &leader;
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
    let RunPrincipal {
        member, binding, ..
    } = &f.assignee;
    let task = Task {
        id: TaskId("task".into()),
        member: member.clone(),
        summary: "Check the example".into(),
        touching: vec![],
        acceptance: vec!["The example runs".into()],
    };
    let generation = "generation";
    f.lifecycle
        .create_task_with_fenced_delivery(
            &RunCommand {
                run: &f.run,
                command_id: "assign",
                occurred_at: 2,
            },
            &f.leader,
            task,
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
    let bind_session = || {
        f.lifecycle.bind_delivery_session_for_offer(
            node,
            &bind,
            hook.clone(),
            Some("native-session".into()),
            Some(generation),
            || Ok(()),
        )
    };
    let bound = bind_session().await.unwrap();
    assert_eq!(bind_session().await.unwrap(), bound);
    assert!(matches!(
        f.lifecycle
            .record_delivery_receipt(node, &receipt(6), Some(6), evidence())
            .await,
        Err(DeliveryReceiptError::Ledger(
            LedgerError::DeliveryTransition(TransitionError::InvalidReceiptEvidence)
        ))
    ));
    f.storage
        .append_delivery_input_admission(
            &delivery,
            node,
            DeliveryInputBinding {
                generation,
                expected_session_id: &binding.session_id,
                bind_event_id: &bound,
            },
            (60_000, 60_000),
            || Ok(()),
        )
        .await
        .unwrap()
        .expect("the fenced delivery admits input");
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

async fn reserved_delivery(reference: Option<&str>) -> (Fixture, TaskId, DeliveryId, String) {
    reserved_delivery_at(reference, 2).await
}

async fn reserved_delivery_at(
    reference: Option<&str>,
    issued_at: i64,
) -> (Fixture, TaskId, DeliveryId, String) {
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
        occurred_at: issued_at,
    };
    f.lifecycle
        .create_task_with_fenced_delivery(
            &command("issue-input"),
            &f.leader,
            task.clone(),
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
        .report_with_body(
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
        .unwrap();
    (f, task, delivery, binding)
}

#[tokio::test]
async fn coordinator_inbox_shows_current_reports_without_confirming_input() {
    for kind in [ReportKind::Progress, ReportKind::Result] {
        let (f, task, delivery, bind) = reserved_delivery(None).await;
        f.storage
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
            .report_with_body(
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
        let status = f.lifecycle.read_status(&f.leader, &f.run).await.unwrap();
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
        .close_task(&command("close-input"), &f.leader, &task, |_, _, _, _| {
            Ok(())
        })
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
    for (error, closing) in [
        (
            f.lifecycle
                .close_task(&command("close"), &f.leader, &task, |_, _, _, _| Ok(()))
                .await
                .unwrap_err(),
            true,
        ),
        (
            f.lifecycle
                .end(&command("end"), &f.leader)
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
        .close_task(&command("close"), &f.leader, &task, |_, _, _, _| Ok(()))
        .await
        .unwrap();
    f.lifecycle.end(&command("end"), &f.leader).await.unwrap();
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
        .append_delivery_input_admission(
            &delivery,
            "node",
            DeliveryInputBinding {
                generation: "generation",
                expected_session_id: "session-worker",
                bind_event_id: &bind,
            },
            (1, 0),
            || Ok(()),
        )
        .await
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
        .create_task_with_delivery(
            &command("later-offer"),
            &f.leader,
            Task {
                id: TaskId("later-assignment".into()),
                member: MemberId("worker".into()),
                summary: "A later offer".into(),
                touching: vec![],
                acceptance: vec!["Result".into()],
            },
            |_| Ok("generation".into()),
        )
        .await
        .unwrap();
    let status = f.lifecycle.read_status(&f.leader, &f.run).await.unwrap();
    assert_eq!(status.pending_deliveries, 2);
    assert!(matches!(
        f.lifecycle.end(&command("end"), &f.leader).await,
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
        admission_generation: None,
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
    let (f, _, delivery, _) = reserved_delivery_with_result(None).await;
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
        .read_inbox(&f.leader, &f.run, &MemberId("leader".into()), None)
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
        admission_generation: None,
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
    let (f, task, delivery, bind) = reserved_delivery_with_result(None).await;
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
                    admission_generation: None,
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
            .close_task(&command("close"), &f.leader, &task, |_, _, _, _| Ok(()))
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
    let status = f.lifecycle.read_status(&f.leader, &f.run).await.unwrap();
    assert_eq!(status.pending_deliveries, 0);
    assert_eq!(status.deferred_deliveries, 1);
    let notice = status.latest_delivery_deferral.unwrap();
    assert_eq!(notice.delivery, delivery);
    assert_eq!(notice.non_submission, Some(details));
    assert!(status.delivery_receipts.is_empty());
    let inbox = f
        .lifecycle
        .read_inbox(&f.leader, &f.run, &MemberId("leader".into()), None)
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
        .close_task(&command("close"), &f.leader, &task, |_, _, _, _| Ok(()))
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

    let RunPrincipal {
        member,
        role,
        binding,
        ..
    } = &f.leader;
    let command = |command_id, occurred_at| RunCommand {
        run: &f.run,
        command_id,
        occurred_at,
    };
    let task = TaskId("rebound-task".into());
    f.lifecycle
        .create_task_with_fenced_delivery(
            &command("issue-rebound-task", 2),
            &f.leader,
            Task {
                id: task.clone(),
                member: member.clone(),
                summary: "Review the fixture".into(),
                touching: vec![],
                acceptance: vec![],
            },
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
        .rebind_member(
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
            |_| async { Ok(((), Ok(()))) },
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
        .bind_delivery_session_for_offer(
            &destination.node_id,
            &receipt_command("rebound-bind", 5),
            hook.clone(),
            Some(hook.session_id.clone()),
            Some("new-generation"),
            || Ok(()),
        )
        .await
        .unwrap();
    f.storage
        .append_delivery_input_admission(
            delivery,
            &destination.node_id,
            DeliveryInputBinding {
                generation: "new-generation",
                expected_session_id: &destination.session_id,
                bind_event_id: &bound,
            },
            (60_000, 60_000),
            || Ok(()),
        )
        .await
        .unwrap()
        .expect("the rebound offer admits input");

    let coordinator = RunPrincipal {
        run: f.run.clone(),
        member: member.clone(),
        role: role.clone(),
        binding: destination.clone(),
        placement_event: None,
    };
    if late {
        f.lifecycle
            .record_delivery_receipt(
                &destination.node_id,
                &receipt_command("rebound-received", 6),
                None,
                DeliveryReceiptEvidence::PaneHandoff,
            )
            .await
            .unwrap();
        f.lifecycle
            .report_with_body(
                &command("result", 7),
                &coordinator,
                &task,
                ReportId("result".into()),
                ReportKind::Result,
                "Fixture report",
            )
            .await
            .unwrap();
        f.lifecycle
            .close_task(
                &command("close-task", 8),
                &coordinator,
                &task,
                |_, _, _, _| Ok(()),
            )
            .await
            .unwrap();
        f.lifecycle
            .end(&command("end-team", 9), &coordinator)
            .await
            .unwrap();
    }
    let receipt_id = f
        .lifecycle
        .record_delivery_receipt(
            &destination.node_id,
            &receipt_command("rebound-turn-start", 10),
            None,
            DeliveryReceiptEvidence::AgentHook(hook),
        )
        .await
        .unwrap();
    let status = f.lifecycle.read_status(&coordinator, &f.run).await.unwrap();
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
    let (_, expiries) = f.storage.scan_delivery_input_expiries(0).await.unwrap();
    assert!(
        expiries.is_empty(),
        "an offer without input admission cannot expire"
    );
    f.lifecycle
        .close_task(&command("close"), &f.leader, &task, |_, _, _, _| Ok(()))
        .await
        .unwrap();
    let canceled = TaskId("canceled-work".into());
    let cancellation_reason = "The remaining work was withdrawn";
    f.lifecycle
        .create_task_with_delivery(
            &command("issue-canceled-work"),
            &f.leader,
            Task {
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
        .cancel_task(
            &command("cancel-work"),
            &f.leader,
            canceled.clone(),
            cancellation_reason.into(),
        )
        .await
        .unwrap();
    f.lifecycle.end(&command("end"), &f.leader).await.unwrap();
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
        .report_with_body(
            &command("input-result"),
            &f.assignee,
            &task,
            ReportId("result".into()),
            ReportKind::Result,
            "Fixture report",
        )
        .await
        .unwrap();
    f.lifecycle
        .create_task_with_delivery(
            &command("issue-input"),
            &f.leader,
            Task {
                id: task.clone(),
                member: MemberId("worker".into()),
                summary: "Run the example".into(),
                touching: vec![],
                acceptance: vec!["The example runs".into()],
            },
            |_| panic!("a recorded Assignment must not be dispatched again"),
        )
        .await
        .unwrap();
    let status = f.lifecycle.read_status(&f.leader, &f.run).await.unwrap();
    assert!(status.ended);
    assert_eq!(status.delivery_receipts.len(), 1);
    assert_eq!(status.delivery_receipts[0].receipt.event_id, receipt);
    assert!(status.delivery_receipts[0].receipt.after_run_end);
    assert_eq!(status.canceled_tasks, 0);
    assert!(status.latest_task_cancellation.is_none());
    assert_eq!(status.member_overview.scope, "none");
    assert!(status.member_overview.members.is_empty());

    assert!(f.lifecycle.read_status(&f.assignee, &f.run).await.is_err());
    assert!(
        f.lifecycle
            .read_inbox(&f.leader, &f.run, &MemberId("leader".into()), None)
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
                .cancel_task(
                    &RunCommand {
                        command_id: "cursor-cancel",
                        ..command
                    },
                    &f.leader,
                    task,
                    "Fixture canceled".into(),
                )
                .await
                .unwrap();
        }
    }
    let first = f
        .lifecycle
        .read_inbox(&f.assignee, &f.run, &worker, None)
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
        .read_inbox(&f.leader, &f.run, &leader, None)
        .await
        .unwrap()
        .next_cursor()
        .unwrap();
    let next = f
        .lifecycle
        .read_inbox(&f.leader, &f.run, &leader, Some(&foreign))
        .await
        .unwrap();
    assert!(
        !next.entries.is_empty(),
        "a cursor advances on its original seat"
    );
    let reused = f
        .lifecycle
        .read_inbox(&f.assignee, &f.run, &worker, Some(&foreign))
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

    let principal = |run: &RunId, role: &RoleId| RunPrincipal {
        placement_event: None,
        run: run.clone(),
        role: role.clone(),
        member: member.clone(),
        binding: binding.clone(),
    };
    let coordinator = RunPrincipal {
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
        .cancel_task(
            &RunCommand {
                command_id: "cancel-before-reseat",
                ..command
            },
            &coordinator,
            task,
            "Canceled before the seat moved".into(),
        )
        .await
        .unwrap();

    let page = f
        .lifecycle
        .read_inbox(&principal(&team, &role), &team, &member, None)
        .await
        .unwrap();
    let cursor = page.cursor_after(page.entries[0].sequence);
    assert!(matches!(
        f.lifecycle
            .read_inbox(&principal(&f.run, &role), &f.run, &member, Some(&cursor))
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
        .seat(
            &RunCommand {
                command_id: "move-worker",
                ..command
            },
            &coordinator,
            &revision,
            &movement,
            None,
            |_| true,
        )
        .await
        .unwrap();
    let new_seat = principal(&team, &spare);
    assert!(matches!(
        f.lifecycle
            .read_inbox(&new_seat, &team, &member, Some(&cursor))
            .await,
        Err(ReadRunError::InvalidCursor)
    ));
    let restarted = f
        .lifecycle
        .read_inbox(&new_seat, &team, &member, None)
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
    let RunPrincipal {
        run,
        member,
        role,
        binding,
        ..
    } = &f.leader;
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
        .read_inbox(&f.leader, run, member, None)
        .await
        .unwrap();
    let cursor = history.cursor_after(history.entries[0].sequence);
    let continuation = f
        .lifecycle
        .read_inbox(&f.leader, run, member, Some(&cursor))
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
        .rebind_member(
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
            |_| async { Ok(((), Ok(()))) },
        )
        .await
        .unwrap();
    let rebound = RunPrincipal {
        run: run.clone(),
        member: member.clone(),
        role: role.clone(),
        binding: destination,
        placement_event: None,
    };
    let restarted = f
        .lifecycle
        .read_inbox(&rebound, run, member, None)
        .await
        .unwrap();
    assert_eq!(restarted.entries.len(), 2);
    let stale = f
        .lifecycle
        .read_inbox(&rebound, run, member, Some(&cursor))
        .await;
    assert!(matches!(stale, Err(ReadRunError::InvalidCursor)));
}

/// An admitted offer and a report of it from a connection other than its own.
async fn admitted_delivery(lease: (i64, i64)) -> (Fixture, TaskId, DeliveryId, String, String) {
    admitted_delivery_at(lease, 2).await
}

async fn admitted_delivery_at(
    lease: (i64, i64),
    issued_at: i64,
) -> (Fixture, TaskId, DeliveryId, String, String) {
    let (f, task, delivery, bind) = reserved_delivery_at(None, issued_at).await;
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
            lease,
            || Ok(()),
        )
        .await
        .unwrap()
        .unwrap();
    (f, task, delivery, bind, admission)
}

async fn report_untaken(
    f: &Fixture,
    delivery: &DeliveryId,
    worker: (&str, &str),
    admission: &str,
    admission_generation: Option<&str>,
) -> Result<String, azami_application::DeliveryReceiptError> {
    let reason = azami_formation::DeliveryNonSubmissionReason::NoticeExpired;
    report_expired(
        f,
        delivery,
        worker,
        (admission, admission_generation),
        reason,
    )
    .await
}

async fn report_expired(
    f: &Fixture,
    delivery: &DeliveryId,
    (node, connection): (&str, &str),
    (admission, admission_generation): (&str, Option<&str>),
    reason: azami_formation::DeliveryNonSubmissionReason,
) -> Result<String, azami_application::DeliveryReceiptError> {
    use azami_formation::{
        DeliveryNativeRoute, DeliveryNonSubmission, DeliveryNonSubmissionReport,
    };
    f.lifecycle
        .defer_delivery(
            node,
            &DeliveryCommand {
                delivery,
                command_id: "untaken",
                occurred_at: 4,
            },
            connection,
            DeliveryDeferralReason::NoEligibleNativeRoute,
            Some(DeliveryNonSubmissionReport {
                admission_event_id: Some(admission),
                admission_generation,
                details: DeliveryNonSubmission {
                    route: DeliveryNativeRoute::SessionSocket,
                    reason,
                },
            }),
        )
        .await
}

/// Offer a deferred Task again and admit its input, as the Server and Worker do.
async fn readmit(f: &Fixture, previous: &DeliveryId, credential: (&str, &[u8; 32])) -> DeliveryId {
    let (_, candidates) = f
        .storage
        .deferred_delivery_candidates(
            "node",
            "generation",
            None,
            0,
            &mut std::collections::HashSet::new(),
        )
        .await
        .unwrap();
    let candidate = candidates
        .iter()
        .find(|candidate| &candidate.delivery == previous)
        .expect("the Task is offered again");
    let session = candidate.destination.session_id.clone();
    let (delivery, notice) = f
        .storage
        .recover_deferred_delivery(
            candidate,
            azami_formation::DeliveryRecoveryOutcome::Ready,
            "generation",
            credential,
            None,
            |_| Ok(()),
        )
        .await
        .unwrap();
    assert!(notice.is_none());
    let delivery = delivery.unwrap();
    let bind = f
        .lifecycle
        .bind_delivery_session_with_credential(
            ("node", None),
            &DeliveryCommand {
                delivery: &delivery,
                command_id: &format!("bind:{}", delivery.0),
                occurred_at: 4,
            },
            azami_formation::DeliveryBindEvidence::NativeHook {
                session_id: session.clone(),
                token_digest: [7; 32],
                native_session_id: Some("native-session".into()),
            },
            false,
            Some("generation"),
            || Ok(()),
        )
        .await
        .unwrap();
    f.storage
        .append_delivery_input_admission(
            &delivery,
            "node",
            DeliveryInputBinding {
                generation: "generation",
                expected_session_id: &session,
                bind_event_id: &bind,
            },
            (60_000, 60_000),
            || Ok(()),
        )
        .await
        .unwrap()
        .unwrap();
    delivery
}

const ENROLLED: (&str, &[u8; 32]) = ("http://127.0.0.1:7413", &[32; 32]);
const COORDINATOR_WINDOW: &str = "coordinator-window";

/// An admitted Task whose coordinator has a window for delivery notices.
async fn notified_delivery() -> (Fixture, TaskId, DeliveryId) {
    // The coordinator's notice expires by the time its Task was created.
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis();
    let (f, task, delivery, _, _) =
        admitted_delivery_at((60_000, 60_000), now.try_into().unwrap()).await;
    azami_storage::test_fixtures::seed_enrolled_worker(&f.storage, "node", ENROLLED.0, ENROLLED.1)
        .await
        .unwrap();
    let binding = &f.leader.binding;
    f.storage
        .remember_direct_window(
            &binding.node_id,
            &binding.pane_id,
            &binding.session_id,
            COORDINATOR_WINDOW,
        )
        .await
        .unwrap();
    (f, task, delivery)
}

async fn waiting_notices(f: &Fixture) -> Vec<String> {
    let binding = &f.leader.binding;
    f.storage
        .waiting_direct_messages_for_window(
            &binding.node_id,
            Some(&binding.pane_id),
            Some(COORDINATOR_WINDOW),
        )
        .await
        .unwrap()
        .ready
        .into_iter()
        .map(|row| row.delivery_id)
        .collect()
}

async fn claim_notice(f: &Fixture, notice: &str) -> Option<String> {
    let binding = &f.leader.binding;
    f.storage
        .claim_direct_offer_with_body(
            notice,
            &binding.node_id,
            (
                Some(&binding.pane_id),
                COORDINATOR_WINDOW,
                &binding.session_id,
            ),
            (
                &MemberId("leader".into()),
                azami_storage::messages::DirectWindowKind::Adapter,
            ),
            "3a303120",
            false,
        )
        .await
        .unwrap()
        .map(|(_, _, body, _)| body.expect("the notice carries its body"))
}

/// Let three notices expire, starting with an admitted one.
async fn expire_three(
    f: &Fixture,
    mut delivery: DeliveryId,
    reason: azami_formation::DeliveryNonSubmissionReason,
) -> DeliveryId {
    for attempt in 1..=3 {
        if attempt > 1 {
            delivery = readmit(f, &delivery, ENROLLED).await;
        }
        let admission = format!("delivery-input:{}", delivery.0);
        // A lost reply can repeat the report.
        for _ in 0..2 {
            report_expired(
                f,
                &delivery,
                ("node", "later"),
                (&admission, Some("generation")),
                reason,
            )
            .await
            .unwrap();
        }
    }
    delivery
}

/// Move the assignee to another conversation and return its continued Task.
async fn move_assignee(f: &Fixture, task: &TaskId, session: &str) -> (SeatBinding, DeliveryId) {
    let worker = MemberId("worker".into());
    let query = azami_storage::MemberEntryQuery {
        binding: &f.leader.binding,
        team: Some(&f.run),
        team_name: None,
        authorize: None,
        allow_ended_coordinator: false,
        infer_task: false,
    };
    let coordinator = f
        .storage
        .with_member_entry(query, ENROLLED, |mut placements| {
            Ok(placements.pop().expect("the coordinator keeps its seat"))
        })
        .await
        .unwrap();
    let authority = azami_storage::RebindAuthority::Coordinator {
        placement: &coordinator,
        admission: Some(azami_storage::MemberWriteAdmission {
            query,
            credential: ENROLLED,
            consume: &|_| Ok(()),
            confirm_live: &|| Ok(()),
            commit_gate: None,
            record_outcome: &|_| {},
        }),
    };
    let (run, previous) = f
        .storage
        .read_rebind_placement(&f.run, &authority, &worker)
        .await
        .unwrap();
    let destination = SeatBinding {
        session_id: session.into(),
        ..run.seat_binding(&worker).unwrap().clone()
    };
    let moved = f
        .storage
        .rebind_member(
            azami_storage::MemberRebind {
                run: &f.run,
                member: &worker,
                previous_placement: &previous,
                destination: &destination,
                binding_revision: "verified-revision",
                command_id: &format!("move:{session}"),
                occurred_at: 6,
            },
            authority,
            |_| async { Ok(((), Ok(()))) },
        )
        .await
        .unwrap();
    let rebound = moved
        .continued
        .into_iter()
        .find_map(|(moved, delivery)| (moved == *task).then_some(delivery))
        .expect("the undelivered Task moves with its assignee");
    (destination, rebound)
}

#[tokio::test]
async fn three_expired_notices_tell_the_coordinator_once_and_leave_the_task_movable() {
    use azami_formation::DeliveryNonSubmissionReason::{DeadlineExpired, NoticeExpired};

    // An older Worker reports the same expiry without naming the notice.
    let (f, _, first) = notified_delivery().await;
    let last = expire_three(&f, first, DeadlineExpired).await;
    let run = f.lifecycle.load_run(&f.run).await.unwrap().unwrap();
    assert!(run.delivery_recovery_target(&last).is_some());
    assert!(waiting_notices(&f).await.is_empty());

    let (f, task, first) = notified_delivery().await;
    let last = expire_three(&f, first, NoticeExpired).await;
    let run = f.lifecycle.load_run(&f.run).await.unwrap().unwrap();
    assert!(run.delivery_recovery_target(&last).is_none());
    let notice = format!("non-delivery:task-notice:{}", last.0);
    assert_eq!(waiting_notices(&f).await, std::slice::from_ref(&notice));
    let body = claim_notice(&f, &notice).await.unwrap();
    assert!(
        body.contains("did not pick up the notice 3 times"),
        "{body}"
    );
    assert!(body.contains(&format!("Task {} ", task.0)), "{body}");
    assert!(body.contains("azami member list"), "{body}");

    // Creating the Task again does not wait for the stopped one.
    f.lifecycle
        .create_task_with_fenced_delivery(
            &RunCommand {
                run: &f.run,
                command_id: "create-again",
                occurred_at: 5,
            },
            &f.leader,
            Task {
                id: TaskId("again".into()),
                member: MemberId("worker".into()),
                summary: "Run the example".into(),
                touching: vec![],
                acceptance: vec!["The example runs".into()],
            },
            |_, _| Ok(("generation".into(), true)),
        )
        .await
        .unwrap();
    let run = f.lifecycle.load_run(&f.run).await.unwrap().unwrap();
    let again = DeliveryId("delivery:create-again".into());
    assert_eq!(run.delivery_deferral_reason(&again), None);
    assert!(!run.has_earlier_window_task(
        run.seat_binding(&MemberId("worker".into())).unwrap(),
        Some(&again),
        azami_formation::WindowTaskOrder::Recovery("generation", None),
    ));

    // So does moving the assignee, and the new window counts from zero.
    let (destination, rebound) = move_assignee(&f, &task, "replacement").await;
    assert_eq!(readmit(&f, &rebound, ENROLLED).await, rebound);
    report_untaken(
        &f,
        &rebound,
        ("node", "later"),
        &format!("delivery-input:{}", rebound.0),
        Some("generation"),
    )
    .await
    .unwrap();
    let run = f.lifecycle.load_run(&f.run).await.unwrap().unwrap();
    assert_eq!(run.delivery_recovery_target(&rebound), Some(&destination));
}

#[tokio::test]
async fn an_earlier_notice_does_not_silence_a_later_stop() {
    use azami_formation::{
        DeliveryNonSubmissionReason::NoticeExpired, DeliveryRecoveryOutcome::UnsupportedRuntime,
    };
    use azami_storage::messages::DirectMessageOutcome;

    #[derive(Debug, PartialEq)]
    enum Earlier {
        Delivered,
        Offered,
        OtherReason,
    }

    for earlier in [Earlier::Delivered, Earlier::Offered, Earlier::OtherReason] {
        let (f, task, first) = notified_delivery().await;
        if earlier == Earlier::OtherReason {
            report_untaken(
                &f,
                &first,
                ("node", "later"),
                &format!("delivery-input:{}", first.0),
                Some("generation"),
            )
            .await
            .unwrap();
            let (_, candidates) = f
                .storage
                .deferred_delivery_candidates(
                    "node",
                    "generation",
                    None,
                    0,
                    &mut std::collections::HashSet::new(),
                )
                .await
                .unwrap();
            f.storage
                .recover_deferred_delivery(
                    &candidates[0],
                    UnsupportedRuntime,
                    "generation",
                    ENROLLED,
                    None,
                    |_| Ok(()),
                )
                .await
                .unwrap();
        } else {
            expire_three(&f, first, NoticeExpired).await;
        }
        let waiting = waiting_notices(&f).await;
        let [notice] = waiting.as_slice() else {
            panic!("{earlier:?}: expected one notice, found {waiting:?}");
        };
        claim_notice(&f, notice).await.unwrap();
        if earlier != Earlier::Offered {
            f.storage
                .record_direct_message_outcome(
                    notice,
                    "node",
                    (COORDINATOR_WINDOW, None),
                    ENROLLED,
                    DirectMessageOutcome::HandedOff,
                )
                .await
                .unwrap();
        }

        let (_, rebound) = move_assignee(&f, &task, "replacement").await;
        // A notice about the window the assignee left is no longer true.
        assert_eq!(claim_notice(&f, notice).await, None, "{earlier:?}");
        let started = readmit(&f, &rebound, ENROLLED).await;
        let last = expire_three(&f, started, NoticeExpired).await;
        let later = format!("non-delivery:task-notice:{}", last.0);
        assert_eq!(
            waiting_notices(&f).await,
            std::slice::from_ref(&later),
            "{earlier:?}"
        );
        let body = claim_notice(&f, &later).await.unwrap();
        assert!(
            body.contains("did not pick up the notice 3 times"),
            "{body}"
        );
    }
}

#[tokio::test]
async fn a_later_connection_reports_only_the_exact_admission_it_names() {
    let (f, _, delivery, bind, admission) = admitted_delivery((60_000, 60_000)).await;
    let other = TaskId("other-assignment".into());
    f.lifecycle
        .create_task_with_delivery(
            &RunCommand {
                run: &f.run,
                command_id: "other-offer",
                occurred_at: 4,
            },
            &f.leader,
            Task {
                id: other.clone(),
                member: MemberId("worker".into()),
                summary: "Another offer".into(),
                touching: vec![],
                acceptance: vec!["Result".into()],
            },
            |_| Ok("generation".into()),
        )
        .await
        .unwrap();
    let other_delivery = f
        .storage
        .read_run_events(&f.run)
        .await
        .unwrap()
        .iter()
        .find_map(|row| match &row.entry.event.transition {
            RunTransition::RegisterDelivery { delivery, task, .. } if *task == other => {
                Some(delivery.clone())
            }
            _ => None,
        })
        .unwrap();
    let before = f.storage.read_run_events(&f.run).await.unwrap();
    // Each row breaks one condition of the accepted report below.
    for (broken, node, target, event, generation) in [
        (
            "node",
            "other-node",
            &delivery,
            &admission,
            Some("generation"),
        ),
        ("admission", "node", &delivery, &bind, Some("generation")),
        (
            "delivery",
            "node",
            &other_delivery,
            &admission,
            Some("generation"),
        ),
        ("generation", "node", &delivery, &admission, Some("later")),
        ("no generation", "node", &delivery, &admission, None),
    ] {
        let refused = report_untaken(&f, target, (node, "later"), event, generation).await;
        assert!(
            matches!(
                refused,
                Err(azami_application::DeliveryReceiptError::UnknownDelivery
                    | azami_application::DeliveryReceiptError::Ledger(
                        LedgerError::DeliveryTransition(_)
                    ))
            ),
            "{broken}: {refused:?}"
        );
        assert_eq!(
            f.storage.read_run_events(&f.run).await.unwrap(),
            before,
            "{broken}"
        );
    }

    let recorded = report_untaken(
        &f,
        &delivery,
        ("node", "later"),
        &admission,
        Some("generation"),
    )
    .await
    .unwrap();
    let events = f.storage.read_run_events(&f.run).await.unwrap();
    assert_eq!(events.len(), before.len() + 1);
    let stored = events.last().unwrap();
    assert_eq!(stored.entry.event_id, recorded);
    assert_eq!(stored.schema_version, 3);
    assert!(matches!(
        &stored.entry.event.transition,
        RunTransition::ConfirmDeliveryNoInput { generation, .. } if generation == "generation"
    ));
    // A lost reply can be repeated on either connection.
    for (connection, generation) in [("later", Some("generation")), ("generation", None)] {
        assert_eq!(
            report_untaken(&f, &delivery, ("node", connection), &admission, generation)
                .await
                .unwrap(),
            recorded
        );
    }
    assert_eq!(f.storage.read_run_events(&f.run).await.unwrap(), events);
}

#[tokio::test]
async fn expiry_and_a_late_untaken_report_leave_one_outcome() {
    for report_first in [None, Some(false), Some(true)] {
        let (f, _, delivery, _, admission) = admitted_delivery((1, 0)).await;
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        let (_, candidates) = f.storage.scan_delivery_input_expiries(0).await.unwrap();
        let [candidate] = candidates.as_slice() else {
            panic!("expected one expired admission");
        };
        let expire = || f.storage.expire_delivery_input(candidate, |_, _, _| Ok(()));
        let report = || {
            report_untaken(
                &f,
                &delivery,
                ("node", "later"),
                &admission,
                Some("generation"),
            )
        };
        let before = f.storage.read_run_events(&f.run).await.unwrap().len();
        let reported = match report_first {
            None => {
                let (expired, reported) = tokio::join!(expire(), report());
                expired.unwrap();
                reported
            }
            Some(false) => {
                expire().await.unwrap();
                report().await
            }
            Some(true) => {
                let reported = report().await;
                expire().await.unwrap();
                reported
            }
        };
        if let Some(first) = report_first {
            assert_eq!(reported.is_ok(), first);
        }
        let events = f.storage.read_run_events(&f.run).await.unwrap();
        assert_eq!(events.len(), before + 1, "{report_first:?}");
        let outcome = &events.last().unwrap().entry.event.transition;
        if reported.is_ok() {
            assert!(matches!(
                outcome,
                RunTransition::ConfirmDeliveryNoInput { .. }
            ));
        } else {
            assert!(matches!(
                reported,
                Err(azami_application::DeliveryReceiptError::Ledger(
                    LedgerError::DeliveryTransition(TransitionError::DeliveryOutcomeRecorded)
                ))
            ));
            assert!(matches!(
                outcome,
                RunTransition::AbandonDeliveryInput { .. }
            ));
        }
    }
}
