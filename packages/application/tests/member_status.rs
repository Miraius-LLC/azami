use azami_application::{InitialSeating, RunLifecycle, RunPrincipal, SeatingCommand};
use azami_formation::{
    FormationDefinition, MemberId, Report, ReportId, ReportKind, RoleId, RunEvent, RunId, RunStart,
    RunTransition, SeatBinding, SeatingActor, SeatingChange, Task, TaskId,
};
use azami_storage::{LedgerActor, MigrationMode, NewLedgerEvent, Storage};
use std::sync::Arc;

fn binding(i: usize) -> SeatBinding {
    SeatBinding {
        window_id: None,
        node_id: "node".into(),
        pane_id: format!("pane-{i}"),
        session_id: format!("session-{i}"),
    }
}
fn principal(i: usize) -> RunPrincipal {
    RunPrincipal {
        placement_event: None,
        run: RunId("run".into()),
        member: MemberId(format!("member-{i}")),
        role: RoleId(format!("role-{i}")),
        binding: binding(i),
    }
}
async fn append(storage: &Storage, n: i64, transition: RunTransition) {
    let entry = NewLedgerEvent {
        event_id: format!("event-{n}"),
        occurred_at: n,
        source_at: None,
        actor: LedgerActor {
            member: Some(match &transition {
                RunTransition::IssueTask { by, .. } => by.clone(),
                RunTransition::RecordReport { report, .. } => report.by.clone(),
                _ => MemberId("member-1".into()),
            }),
            ..Default::default()
        },
        node_id: None,
        command_id: Some(format!("command-{n}")),
        causation_id: None,
        event: RunEvent {
            run: RunId("run".into()),
            transition,
        },
    };
    if let RunTransition::RecordReport { report, .. } = &entry.event.transition {
        let index = report
            .by
            .0
            .strip_prefix("member-")
            .unwrap()
            .parse()
            .unwrap();
        let mut entry = entry;
        entry.actor.role = Some(RoleId(format!("role-{index}")));
        entry.actor.session_id = Some(binding(index).session_id);
        storage
            .append_member_report_with_notification(&entry, &binding(index), "fixture report", None)
            .await
            .map(|(result, _)| result)
            .unwrap();
    } else {
        storage.append_run_command(&[entry]).await.unwrap();
    }
}
#[tokio::test]
async fn canceled_work_reports_and_multiple_tasks_have_authorized_owners() {
    let sqlite_fixture = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    let storage = Arc::new(Storage::connect(sqlite_fixture.url()).await.unwrap());
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap();
    let lifecycle = RunLifecycle::new(storage.clone());
    let run = RunId("run".into());
    let actor = SeatingActor::Operator {
        operator_id: "operator".into(),
    };
    let definition = format!(
        "version=1\nid='team'\ncoordinator='role-1'\n{}",
        (1..=8)
            .map(|i| format!("[[roles]]\nid='role-{i}'\n"))
            .collect::<String>()
    );
    lifecycle
        .start_with_seating(
            &SeatingCommand {
                run: &run,
                command_id: "start",
                occurred_at: 0,
                actor: &actor,
            },
            InitialSeating {
                start: RunStart {
                    definition: FormationDefinition::from_toml(&definition).unwrap(),
                    definition_digest: "digest".into(),
                    azami_version: "0.0.2".into(),
                    policy_version: "1".into(),
                    enrolled_create: None,
                },
                operator_id: "operator".into(),
                communication_tag: None,
                source_run: None,
                seats: (1..=8)
                    .map(|i| SeatingChange::Add {
                        role: RoleId(format!("role-{i}")),
                        member: MemberId(format!("member-{i}")),
                        binding: binding(i),
                    })
                    .collect(),
            },
            |_| true,
        )
        .await
        .unwrap();
    let empty = lifecycle
        .read_status_with_entry(&principal(1), &run, None)
        .await
        .unwrap();
    assert_eq!(empty.member_overview.members.len(), 8);
    assert!(
        empty
            .member_overview
            .members
            .iter()
            .all(|m| m.open_tasks.is_empty())
    );
    for i in 2..=9 {
        append(
            &storage,
            i as i64,
            RunTransition::IssueTask {
                by: MemberId("member-1".into()),
                task: Task {
                    id: TaskId(format!("task:{i}")),
                    member: MemberId(format!("member-{}", if i == 9 { 4 } else { i })),
                    summary: "Review".into(),
                    touching: vec![],
                    acceptance: vec!["Record findings".into()],
                },
            },
        )
        .await;
    }
    append(
        &storage,
        10,
        RunTransition::RecordReport {
            task: TaskId("task:2".into()),
            report: Report {
                id: ReportId("question".into()),
                kind: ReportKind::Progress,
                by: MemberId("member-2".into()),
            },
        },
    )
    .await;
    for i in 2..=3 {
        lifecycle
            .cancel_task_with_entry(
                &azami_application::RunCommand {
                    run: &run,
                    command_id: &format!("cancel-{i}"),
                    occurred_at: 10 + i,
                },
                &principal(1),
                TaskId(format!("task:{i}")),
                "Replaced".into(),
                None,
            )
            .await
            .unwrap();
    }
    append(
        &storage,
        14,
        RunTransition::RecordReport {
            task: TaskId("task:5".into()),
            report: Report {
                id: ReportId("result".into()),
                kind: ReportKind::Result,
                by: MemberId("member-5".into()),
            },
        },
    )
    .await;
    let status = lifecycle
        .read_status_with_entry(&principal(1), &run, None)
        .await
        .unwrap();
    let rows = status.member_overview.members;
    assert_eq!(rows.len(), 8);
    assert!(rows[1].open_tasks.is_empty() && rows[2].open_tasks.is_empty());
    assert_eq!(
        rows[1].latest_report.as_ref().unwrap().task_state,
        "canceled"
    );
    assert!(rows[2].latest_report.is_none());
    assert_eq!(
        rows[2].latest_cancellation.as_ref().unwrap().task.0,
        "task:3"
    );
    assert_eq!(
        rows[3]
            .open_tasks
            .iter()
            .map(|t| t.task.0.as_str())
            .collect::<Vec<_>>(),
        ["task:4", "task:9"]
    );
    assert!(rows[4].open_tasks[0].has_result);
    let own = lifecycle
        .read_status_with_entry(&principal(3), &run, None)
        .await
        .unwrap()
        .member_overview;
    assert_eq!(own.scope, "self");
    assert_eq!(own.members.len(), 1);
    assert_eq!(own.members[0].member.0, "member-3");
    assert!(
        lifecycle
            .read_status_with_entry(&principal(99), &run, None)
            .await
            .is_err()
    );
    assert!(
        lifecycle
            .read_status_with_entry(
                &RunPrincipal {
                    run: RunId("other".into()),
                    ..principal(1)
                },
                &run,
                None
            )
            .await
            .is_err()
    );
}

#[tokio::test]
async fn legacy_unowned_runs_retain_their_authorization_rejection() {
    let sqlite_fixture = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    let storage = Arc::new(Storage::connect(sqlite_fixture.url()).await.unwrap());
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap();
    let lifecycle = RunLifecycle::new(storage.clone());
    let run = RunId("empty".into());
    // Legacy Runs may contain a Start before any seating Events.
    storage
        .append_run_event(&NewLedgerEvent {
            event_id: "legacy-start".into(),
            occurred_at: 0,
            source_at: None,
            actor: LedgerActor::default(),
            node_id: None,
            command_id: None,
            causation_id: None,
            event: RunEvent {
                run: run.clone(),
                transition: RunTransition::Start(Box::new(RunStart {
                    definition: FormationDefinition::from_toml(
                        "version=1\nid='team'\ncoordinator='lead'\n[[roles]]\nid='lead'\n",
                    )
                    .unwrap(),
                    definition_digest: "digest".into(),
                    azami_version: "0.0.2".into(),
                    policy_version: "1".into(),
                    enrolled_create: None,
                })),
            },
        })
        .await
        .unwrap();
    assert!(
        lifecycle
            .read_status_with_entry(
                &RunPrincipal {
                    placement_event: None,
                    run: run.clone(),
                    member: MemberId("lead".into()),
                    role: RoleId("lead".into()),
                    binding: binding(1),
                },
                &run,
                None
            )
            .await
            .is_err()
    );
}
