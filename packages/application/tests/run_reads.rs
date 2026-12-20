use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use azami_application::{
    DeliveryCommand, DeliveryReceiptEvidence, InitialSeating, ReadRunError, RunCommand,
    RunLifecycle, RunPrincipal, SeatingCommand,
};
use azami_formation::{
    DeliveryDeferralReason, DeliveryId, FormationDefinition, MemberId, ReportId, ReportKind,
    RoleId, RunEvent, RunId, RunStart, RunTransition, SeatBinding, SeatingActor, SeatingChange,
    Task, TaskId,
};
use azami_storage::{LedgerActor, MigrationMode, NewLedgerEvent, Storage};

#[tokio::test]
async fn reads_committed_work_without_delivery_and_pages_only_the_recipient() {
    let storage = Arc::new(Storage::connect("sqlite://:memory:").await.unwrap());
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap();
    let lifecycle = RunLifecycle::new(storage.clone());
    let run = RunId("run".into());
    let lead = MemberId("lead".into());
    let member = MemberId("member".into());
    let member_role = RoleId("member".into());
    let binding = |pane: &str| SeatBinding {
        window_id: None,
        node_id: "node".into(),
        pane_id: pane.into(),
        session_id: format!("session-{pane}"),
    };
    let actor = SeatingActor::Operator {
        operator_id: "operator".into(),
    };
    let start = SeatingCommand {
        run: &run,
        command_id: "start",
        occurred_at: 0,
        actor: &actor,
    };
    lifecycle.start_with_seating(
        &start,
        InitialSeating {
            start: RunStart {
                definition: FormationDefinition::from_toml(
                    "version = 1\nid = 'team'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n[[roles]]\nid = 'member'\n",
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
                SeatingChange::Add { role: RoleId("lead".into()), member: lead.clone(), binding: binding("lead") },
                SeatingChange::Add { role: member_role.clone(), member: member.clone(), binding: binding("member") },
            ],
        },
        |_| true,
    ).await.unwrap();
    for index in 0..53 {
        let id = format!("task-{index}");
        let recipient = if index == 0 || index == 51 {
            &lead
        } else {
            &member
        };
        storage
            .append_run_command(&[NewLedgerEvent {
                event_id: id.clone(),
                occurred_at: index,
                source_at: None,
                actor: LedgerActor {
                    member: Some(lead.clone()),
                    ..Default::default()
                },
                node_id: None,
                command_id: Some(id.clone()),
                causation_id: None,
                event: RunEvent {
                    run: run.clone(),
                    transition: RunTransition::IssueTask {
                        by: lead.clone(),
                        task: Task {
                            id: TaskId(id),
                            member: recipient.clone(),
                            summary: "Review the change".into(),
                            touching: Vec::new(),
                            acceptance: vec!["Record the result".into()],
                        },
                    },
                },
            }])
            .await
            .unwrap();
    }

    let operator = RunPrincipal::deployment_operator();
    let principal = RunPrincipal::Member {
        placement_event: None,
        run: run.clone(),
        member: member.clone(),
        role: member_role.clone(),
        binding: binding("member"),
    };
    let status = lifecycle.read_status(&operator, &run).await.unwrap();
    assert_eq!(status.formation_id, "team");
    assert_eq!(status.seated_roles, 2);
    assert_eq!(status.open_tasks, 53);
    assert!(!status.ended);
    let own_status = lifecycle.read_status(&principal, &run).await.unwrap();
    assert_eq!(own_status.open_tasks, status.open_tasks);
    assert_eq!(own_status.ledger_sequence, status.ledger_sequence);
    assert_eq!(status.member_overview.scope, "run");
    assert_eq!(status.member_overview.members.len(), 2);
    assert_eq!(own_status.member_overview.scope, "self");
    assert_eq!(own_status.member_overview.members.len(), 1);
    assert_eq!(own_status.member_overview.members[0].open_tasks.len(), 51);

    let first = lifecycle
        .read_inbox(&principal, &run, &member, None)
        .await
        .unwrap();
    assert_eq!(first.entries.len(), 50);
    assert_eq!(first.entries[0].task.0, "task-1");
    assert_eq!(first.entries[49].task.0, "task-50");
    let second = lifecycle
        .read_inbox(&principal, &run, &member, first.next_cursor().as_deref())
        .await
        .unwrap();
    assert_eq!(second.entries.len(), 1);
    assert_eq!(second.entries[0].command_id.as_deref(), Some("task-52"));
    assert_eq!(second.entries[0].sequence, status.ledger_sequence);
    assert_eq!(second.entries[0].summary, "Review the change");
    assert_eq!(second.entries[0].acceptance, ["Record the result"]);
    assert_eq!(second.next_after, None);

    assert!(matches!(
        lifecycle
            .read_inbox(&principal, &run, &member, Some("-1"))
            .await,
        Err(ReadRunError::InvalidCursor)
    ));
    assert!(matches!(
        lifecycle.read_inbox(&principal, &run, &lead, None).await,
        Err(ReadRunError::Load(_))
    ));
    assert!(matches!(
        lifecycle.read_inbox(&operator, &run, &member, None).await,
        Err(ReadRunError::Load(_))
    ));
    assert!(matches!(
        lifecycle
            .read_status(&principal, &RunId("other-run".into()))
            .await,
        Err(ReadRunError::Load(_))
    ));

    let task = TaskId("task-1".into());
    let legacy = RunCommand {
        run: &run,
        command_id: "legacy",
        occurred_at: 54,
    };
    let modern = RunCommand {
        command_id: "modern",
        occurred_at: i64::try_from(
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_millis(),
        )
        .unwrap(),
        ..legacy
    };
    lifecycle
        .report_with_body(
            &legacy,
            &principal,
            &task,
            ReportId("legacy".into()),
            ReportKind::Progress,
            "Fixture report",
        )
        .await
        .unwrap();
    let expected = lifecycle
        .report_with_body(
            &modern,
            &principal,
            &task,
            ReportId("modern".into()),
            ReportKind::Result,
            "Replayed the fixture. 運用結果",
        )
        .await
        .unwrap();
    let coordinator = RunPrincipal::Member {
        placement_event: None,
        run: run.clone(),
        member: lead.clone(),
        role: RoleId("lead".into()),
        binding: binding("lead"),
    };
    for caller in [&operator, &coordinator, &principal] {
        let page = lifecycle
            .read_task_reports(caller, &run, &task, 0)
            .await
            .unwrap();
        assert_eq!(page.entries.len(), 2);
        assert_eq!(page.entries[0].report.id.0, "legacy");
        assert_eq!(page.entries[0].body, None);
        let report = &page.entries[1];
        assert_eq!(report.sequence, expected.sequences[0]);
        assert_eq!(report.report.id.0, "modern");
        assert_eq!(report.report.by, member);
        assert_eq!(
            report.body.as_deref(),
            Some("Replayed the fixture. 運用結果")
        );
        assert_eq!(page.next_after, None);
        let exclusive = lifecycle
            .read_task_reports(caller, &run, &task, report.sequence)
            .await
            .unwrap();
        assert!(exclusive.entries.is_empty());
    }
    assert!(matches!(
        lifecycle
            .read_task_reports(&RunPrincipal::Worker, &run, &task, 0)
            .await,
        Err(ReadRunError::Load(_))
    ));
    assert!(matches!(
        lifecycle
            .read_task_reports(&principal, &run, &TaskId("task-0".into()), 0)
            .await,
        Err(ReadRunError::Load(_))
    ));

    let other_task = TaskId("task-0".into());
    let foreign = lifecycle
        .report_with_body(
            &RunCommand {
                command_id: "other-task-report",
                ..modern
            },
            &coordinator,
            &other_task,
            ReportId("other-task-report".into()),
            ReportKind::Progress,
            "Fixture report",
        )
        .await
        .unwrap();
    assert!(matches!(
        lifecycle
            .read_task_reports(&coordinator, &run, &task, foreign.sequences[0])
            .await,
        Err(ReadRunError::InvalidCursor)
    ));

    let register = async |delivery: &DeliveryId, destination: SeatBinding| {
        storage
            .append_run_command(&[NewLedgerEvent {
                event_id: delivery.0.clone(),
                occurred_at: 56,
                source_at: None,
                actor: LedgerActor::default(),
                node_id: Some(destination.node_id.clone()),
                command_id: Some(delivery.0.clone()),
                causation_id: None,
                event: RunEvent {
                    run: run.clone(),
                    transition: RunTransition::RegisterDelivery {
                        delivery: delivery.clone(),
                        task: task.clone(),
                        destination,
                    },
                },
            }])
            .await
            .unwrap();
    };
    let old_delivery = DeliveryId("original-delivery".into());
    let deferred = DeliveryId("deferred-delivery".into());
    register(&old_delivery, binding("member")).await;
    register(&deferred, binding("member")).await;
    storage
        .append_run_command(&[NewLedgerEvent {
            event_id: "deferred".into(),
            occurred_at: 57,
            source_at: None,
            actor: LedgerActor::default(),
            node_id: Some("node".into()),
            command_id: Some("deferred".into()),
            causation_id: None,
            event: RunEvent {
                run: run.clone(),
                transition: RunTransition::DeferDelivery {
                    delivery: deferred.clone(),
                    generation: None,
                    reason: DeliveryDeferralReason::WorkerUnavailable,
                },
            },
        }])
        .await
        .unwrap();
    let received = async |delivery: &DeliveryId, command_id: &str| {
        lifecycle
            .record_delivery_receipt(
                "node",
                &DeliveryCommand {
                    command_id,
                    delivery,
                    occurred_at: 58,
                },
                None,
                DeliveryReceiptEvidence::PaneHandoff,
            )
            .await
            .unwrap();
    };
    received(&old_delivery, "original-received").await;
    let status = lifecycle.read_status(&operator, &run).await.unwrap();
    assert_eq!(status.deferred_deliveries, 1);
    assert_eq!(status.latest_delivery_deferral.unwrap().delivery, deferred);
    assert_eq!(status.delivery_receipts.len(), 1);
    assert_eq!(status.delivery_receipts[0].delivery, old_delivery);
    assert!(
        lifecycle
            .read_status(&principal, &run)
            .await
            .unwrap()
            .delivery_receipts
            .is_empty()
    );
    let original = lifecycle
        .read_inbox(&principal, &run, &member, None)
        .await
        .unwrap();
    assert_eq!(
        original.entries[0].delivery_receipts,
        status.delivery_receipts
    );

    let successor = MemberId("successor".into());
    let changes = [SeatingChange::Transfer {
        role: member_role.clone(),
        outgoing: member,
        successor: successor.clone(),
        binding: binding("successor"),
        tasks: (1..53)
            .filter(|index| *index != 51)
            .map(|index| TaskId(format!("task-{index}")))
            .collect(),
    }];
    let projection = lifecycle.load_run(&run).await.unwrap().unwrap();
    lifecycle
        .apply_seating_plan(
            &SeatingCommand {
                command_id: "transfer",
                occurred_at: 59,
                ..start
            },
            &projection.seating_revision(&changes),
            &changes,
            |_| true,
        )
        .await
        .unwrap();
    let transferred = lifecycle.read_status(&operator, &run).await.unwrap();
    let successor_row = transferred
        .member_overview
        .members
        .iter()
        .find(|row| row.member == successor)
        .unwrap();
    assert!(successor_row.latest_report.is_none());
    let owned = successor_row
        .open_tasks
        .iter()
        .find(|row| row.task == task)
        .unwrap();
    assert_eq!(owned.latest_report.as_ref().unwrap().report.by.0, "member");
    assert!(owned.has_result);
    assert!(lifecycle.read_status(&principal, &run).await.is_err());
    let new_delivery = DeliveryId("successor-delivery".into());
    register(&new_delivery, binding("successor")).await;
    received(&new_delivery, "successor-received").await;
    let principal = RunPrincipal::Member {
        placement_event: None,
        run: run.clone(),
        member: successor.clone(),
        role: member_role,
        binding: binding("successor"),
    };
    let inbox = lifecycle
        .read_inbox(&principal, &run, &successor, None)
        .await
        .unwrap();
    let entry = inbox
        .entries
        .iter()
        .find(|entry| entry.task == task)
        .unwrap();
    assert_eq!(entry.delivery_receipts.len(), 1);
    assert_eq!(entry.delivery_receipts[0].delivery, new_delivery);
    let paged = lifecycle
        .read_inbox(
            &principal,
            &run,
            &successor,
            Some(&inbox.cursor_after(entry.sequence)),
        )
        .await
        .unwrap();
    assert!(
        paged
            .entries
            .iter()
            .all(|entry| entry.delivery_receipts.is_empty())
    );

    let canceled = TaskId("task-0".into());
    lifecycle
        .cancel_task(
            &RunCommand {
                run: &run,
                command_id: "cancel-lead-task",
                occurred_at: 60,
            },
            &coordinator,
            canceled.clone(),
            "No longer needed".into(),
        )
        .await
        .unwrap();
    let first = lifecycle
        .read_inbox_with_entry(&coordinator, &run, &lead, None, true, None)
        .await
        .unwrap();
    assert_eq!(first.entries.len(), 50);
    assert!(!first.entries.iter().any(|entry| entry.task == canceled));
    let transferred = first
        .entries
        .iter()
        .find(|entry| entry.task == task)
        .unwrap();
    assert_eq!(transferred.task_details, Some(("open", successor.clone())));
    let second = lifecycle
        .read_inbox_with_entry(
            &coordinator,
            &run,
            &lead,
            first.next_cursor().as_deref(),
            true,
            None,
        )
        .await
        .unwrap();
    assert_eq!(second.entries.len(), 2);
    assert!(second.next_cursor().is_none());
    let mut ids = std::collections::HashSet::new();
    let mut previous = 0;
    for entry in first.entries.iter().chain(&second.entries) {
        assert!(ids.insert(&entry.task), "duplicate Task in open list");
        assert!(entry.sequence > previous);
        previous = entry.sequence;
    }
    let member_page = lifecycle
        .read_inbox_with_entry(&principal, &run, &successor, None, true, None)
        .await
        .unwrap();
    assert!(
        !member_page
            .entries
            .iter()
            .any(|entry| entry.task.0 == "task-51")
    );
    let history = lifecycle
        .read_inbox(&coordinator, &run, &lead, None)
        .await
        .unwrap();
    let archived = history
        .entries
        .iter()
        .find(|entry| entry.task == canceled)
        .unwrap();
    assert_eq!(archived.task_details, Some(("canceled", lead)));
}
