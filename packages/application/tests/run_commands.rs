use std::sync::Arc;

use azami_application::{
    InitialSeating, RunAuthorizationError, RunCommand, RunCommandError, RunLifecycle, RunPrincipal,
    SeatingCommand,
};
use azami_formation::{
    Assignment, AssignmentId, FormationDefinition, MemberId, ReportId, ReportKind, RoleId,
    RunEvent, RunId, RunStart, RunTransition, SeatBinding, SeatingActor, SeatingChange,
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
    let storage = Arc::new(Storage::connect("sqlite://:memory:").await.unwrap());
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
    assert_eq!(events.len(), initial_event_count + 2);
    let recorded = events.last().unwrap();
    assert_eq!(recorded.entry.actor.member, Some(member.clone()));
    assert_eq!(
        recorded.entry.actor.session_id.as_deref(),
        Some(binding.session_id.as_str())
    );

    let RunPrincipal::Member {
        member: coordinator,
        ..
    } = &leader
    else {
        panic!("the coordinator is a Member");
    };
    storage
        .append_run_event(&NewLedgerEvent {
            event_id: "close".into(),
            occurred_at: 5,
            source_at: None,
            actor: LedgerActor {
                member: Some(coordinator.clone()),
                ..LedgerActor::default()
            },
            node_id: None,
            command_id: None,
            causation_id: None,
            event: RunEvent {
                run: run.clone(),
                transition: RunTransition::CloseAssignment {
                    by: coordinator.clone(),
                    assignment: assignment.id.clone(),
                },
            },
        })
        .await
        .unwrap();
    lifecycle.end(&end, &leader).await.unwrap();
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
