use azami_application::{RunAuthorizationError, RunIntent, RunPrincipal};
use azami_formation::{
    FormationDefinition, FormationId, MemberId, Report, ReportId, ReportKind, RoleId, Run,
    RunEvent, RunId, RunStart, RunTransition, SeatBinding, SeatingActor, SeatingChange, Task,
    TaskId, TransitionError,
};

const DEFINITION: &str = "version = 1\nid = 'team'\ncoordinator = 'coordinator'\n[[roles]]\nid = 'coordinator'\n[[roles]]\nid = 'worker'\n";

fn binding(pane: &str) -> SeatBinding {
    SeatBinding {
        window_id: None,
        node_id: "node".into(),
        pane_id: pane.into(),
        session_id: format!("session-{pane}"),
    }
}

fn run_with_assignment(id: &str) -> (Run, RunPrincipal, RunPrincipal, TaskId) {
    let run = RunId(id.into());
    let coordinator = MemberId("coordinator".into());
    let assignee = MemberId("assignee".into());
    let coordinator_role = RoleId("coordinator".into());
    let worker_role = RoleId("worker".into());
    let coordinator_binding = binding("one");
    let assignee_binding = binding("two");
    let task = TaskId("work".into());
    let event = |transition| RunEvent {
        run: run.clone(),
        transition,
    };
    let mut current = Run::replay(&[
        event(RunTransition::StartWithSeating {
            name: None,
            start: Box::new(RunStart {
                definition: FormationDefinition::from_toml(DEFINITION).unwrap(),
                definition_digest: "fixture-digest".into(),
                azami_version: "0.0.1".into(),
                policy_version: "1".into(),
                enrolled_create: None,
            }),
            operator_id: "operator".into(),
            communication_tag: None,
            source_run: None,
            seats: 2,
        }),
        event(RunTransition::ChangeSeat(SeatingChange::Add {
            role: coordinator_role.clone(),
            member: coordinator.clone(),
            binding: coordinator_binding.clone(),
        })),
        event(RunTransition::ChangeSeat(SeatingChange::Add {
            role: worker_role.clone(),
            member: assignee.clone(),
            binding: assignee_binding.clone(),
        })),
    ])
    .unwrap();
    current
        .apply(&event(RunTransition::IssueTask {
            by: coordinator.clone(),
            task: Task {
                id: task.clone(),
                member: assignee.clone(),
                summary: "Review the change".into(),
                touching: Vec::new(),
                acceptance: vec!["Record the result".into()],
            },
        }))
        .unwrap();

    let lead = RunPrincipal {
        placement_event: None,
        run: run.clone(),
        member: coordinator,
        role: coordinator_role,
        binding: coordinator_binding,
    };
    let worker = RunPrincipal {
        placement_event: None,
        run,
        member: assignee,
        role: worker_role,
        binding: assignee_binding,
    };
    (current, lead, worker, task)
}

#[test]
fn current_authority_and_assignment_determine_access() {
    let (run, coordinator, assignee, task) = run_with_assignment("team-run");
    let recipient = MemberId("assignee".into());
    let create_task = RunIntent::CreateTask {
        assignee: &recipient,
    };
    let report = RunIntent::Report { task: &task };
    let inbox = RunIntent::Inbox {
        recipient: &recipient,
    };

    for intent in [
        RunIntent::Status,
        RunIntent::Seat,
        RunIntent::End,
        RunIntent::CancelTask,
    ] {
        assert!(matches!(
            coordinator.authorize(&run, intent),
            Ok(SeatingActor::Member { .. })
        ));
    }

    assert_eq!(
        assignee.authorize(&run, RunIntent::CancelTask),
        Err(RunAuthorizationError::Denied)
    );
    assert!(coordinator.authorize(&run, create_task).is_ok());
    assert!(assignee.authorize(&run, RunIntent::Status).is_ok());
    assert!(assignee.authorize(&run, inbox).is_ok());
    assert!(assignee.authorize(&run, report).is_ok());
    assert_eq!(
        coordinator.authorize(&run, report),
        Err(RunAuthorizationError::Denied)
    );
    assert_eq!(
        coordinator.authorize(&run, inbox),
        Err(RunAuthorizationError::Denied)
    );
    assert_eq!(
        assignee.authorize(&run, create_task),
        Err(RunAuthorizationError::Denied)
    );
    assert_eq!(
        assignee.authorize(&run, RunIntent::Seat),
        Err(RunAuthorizationError::Denied)
    );
    assert_eq!(
        assignee.authorize(&run, RunIntent::End),
        Err(RunAuthorizationError::Denied)
    );
}

#[test]
fn the_domain_rejects_a_report_on_a_closed_assignment() {
    let (mut run, coordinator, assignee, task) = run_with_assignment("closed-work");
    let run_id = run.id().clone();
    let event = |transition| RunEvent {
        run: run_id.clone(),
        transition,
    };
    let report = |id: &str| RunTransition::RecordReport {
        task: task.clone(),
        report: Report {
            id: ReportId(id.into()),
            kind: ReportKind::Result,
            by: MemberId("assignee".into()),
        },
    };
    run.apply(&event(report("first"))).unwrap();
    run.apply(&event(RunTransition::CloseTask {
        by: MemberId("coordinator".into()),
        task: task.clone(),
    }))
    .unwrap();

    let intent = RunIntent::Report { task: &task };
    assert!(assignee.authorize(&run, intent).is_ok());
    assert_eq!(
        coordinator.authorize(&run, intent),
        Err(RunAuthorizationError::Denied),
    );
    assert_eq!(
        run.apply(&event(report("second"))),
        Err(TransitionError::TaskClosed),
    );
}

#[test]
fn member_authority_does_not_cross_runs_or_survive_seat_replacement() {
    let (mut run, coordinator, assignee, task) = run_with_assignment("first");
    let (other, _, _, _) = run_with_assignment("second");
    assert_eq!(
        coordinator.authorize(&other, RunIntent::Seat),
        Err(RunAuthorizationError::Denied)
    );
    assert_eq!(
        assignee.authorize(&other, RunIntent::Status),
        Err(RunAuthorizationError::Denied)
    );
    assert_eq!(
        assignee.authorize(&other, RunIntent::Report { task: &task }),
        Err(RunAuthorizationError::Denied),
    );

    run.apply(&RunEvent {
        run: run.id().clone(),
        transition: RunTransition::SeatMember {
            member: MemberId("replacement".into()),
            role: RoleId("coordinator".into()),
        },
    })
    .unwrap();
    assert_eq!(
        coordinator.authorize(&run, RunIntent::Status),
        Err(RunAuthorizationError::Denied)
    );
    assert_eq!(
        coordinator.authorize(&run, RunIntent::Seat),
        Err(RunAuthorizationError::Denied)
    );

    let mut stale = assignee;
    stale.binding.session_id = "stale-session".into();
    assert_eq!(
        stale.authorize(&run, RunIntent::Status),
        Err(RunAuthorizationError::Denied)
    );
}

#[test]
fn follow_on_start_keeps_formation_owner_and_member_actor() {
    let (run, coordinator, assignee, _) = run_with_assignment("source");
    let formation = FormationId("team".into());
    let follow_on = coordinator.authorize_start(&formation, Some(&run)).unwrap();
    assert_eq!(follow_on.operator_id, "operator");
    assert!(
        matches!(follow_on.actor, SeatingActor::Member { member, .. } if member == MemberId("coordinator".into()))
    );
    assert_eq!(
        coordinator.authorize_start(&formation, None),
        Err(RunAuthorizationError::Denied)
    );
    assert_eq!(
        assignee.authorize_start(&formation, Some(&run)),
        Err(RunAuthorizationError::Denied)
    );
    assert_eq!(
        coordinator.authorize_start(&FormationId("other".into()), Some(&run)),
        Err(RunAuthorizationError::SourceFormationMismatch),
    );
    assert_eq!(
        assignee.authorize_start(&FormationId("other".into()), Some(&run)),
        Err(RunAuthorizationError::Denied),
    );
}

#[test]
fn an_ended_run_retains_only_ended_status_for_its_coordinator() {
    let start = RunStart {
        definition: FormationDefinition::from_toml(DEFINITION).unwrap(),
        definition_digest: "fixture-digest".into(),
        azami_version: "0.0.1".into(),
        policy_version: "1".into(),
        enrolled_create: None,
    };
    let id = RunId("ended".into());
    let event = |transition| RunEvent {
        run: id.clone(),
        transition,
    };
    let member = MemberId("coordinator".into());
    let role = RoleId("coordinator".into());
    let seat = binding("one");
    let assignee = MemberId("assignee".into());
    let worker_role = RoleId("worker".into());
    let worker_seat = binding("two");
    let mut run = Run::replay(&[
        event(RunTransition::StartWithSeating {
            name: None,
            start: Box::new(start),
            operator_id: "operator".into(),
            communication_tag: None,
            source_run: None,
            seats: 2,
        }),
        event(RunTransition::ChangeSeat(SeatingChange::Add {
            role: role.clone(),
            member: member.clone(),
            binding: seat.clone(),
        })),
        event(RunTransition::ChangeSeat(SeatingChange::Add {
            role: worker_role.clone(),
            member: assignee.clone(),
            binding: worker_seat.clone(),
        })),
    ])
    .unwrap();
    let authenticated_member = RunPrincipal {
        placement_event: None,
        run: id.clone(),
        member: member.clone(),
        role,
        binding: seat,
    };
    let authenticated_assignee = RunPrincipal {
        placement_event: None,
        run: id.clone(),
        member: assignee,
        role: worker_role,
        binding: worker_seat,
    };
    let inbox = RunIntent::Inbox { recipient: &member };
    for intent in [RunIntent::Status, inbox] {
        assert!(authenticated_member.authorize(&run, intent).is_ok());
    }
    assert_eq!(
        authenticated_member.authorize(&run, RunIntent::ReadEndedTeamStatus),
        Err(RunAuthorizationError::Denied),
    );

    run.apply(&event(RunTransition::End)).unwrap();

    for intent in [RunIntent::Status, inbox] {
        assert_eq!(
            authenticated_member.authorize(&run, intent),
            Err(RunAuthorizationError::Denied),
        );
    }
    assert!(
        authenticated_member
            .authorize(&run, RunIntent::ReadEndedTeamStatus)
            .is_ok()
    );
    assert_eq!(
        authenticated_assignee.authorize(&run, RunIntent::ReadEndedTeamStatus),
        Err(RunAuthorizationError::Denied),
    );
    for intent in [RunIntent::Seat, RunIntent::End] {
        assert_eq!(
            authenticated_member.authorize(&run, intent),
            Err(RunAuthorizationError::RunEnded),
        );
        assert_eq!(
            authenticated_assignee.authorize(&run, intent),
            Err(RunAuthorizationError::Denied),
        );
    }
}

#[tokio::test]
async fn authorized_follow_on_start_preserves_actor_in_the_ledger() {
    use std::sync::Arc;

    use azami_application::{InitialSeating, RunLifecycle, SeatingCommand};
    use azami_storage::{LedgerError, MigrationMode, Storage};

    let directory = tempfile::tempdir().unwrap();
    let url = format!(
        "sqlite://{}?mode=rwc",
        directory.path().join("state.db").display()
    );
    let storage = Arc::new(Storage::connect(&url).await.unwrap());
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap();
    let lifecycle = RunLifecycle::new(Arc::clone(&storage));
    let start = RunStart {
        definition: FormationDefinition::from_toml(DEFINITION).unwrap(),
        definition_digest: "fixture-digest".into(),
        azami_version: "0.0.1".into(),
        policy_version: "1".into(),
        enrolled_create: None,
    };
    let operator_actor = SeatingActor::Operator {
        operator_id: "operator".into(),
    };
    let lead = MemberId("lead".into());
    let role = RoleId("coordinator".into());
    let seat = binding("one");
    let source = RunId("source".into());
    let first = SeatingCommand {
        run: &source,
        command_id: "first",
        occurred_at: 1,
        actor: &operator_actor,
    };
    let initial = InitialSeating {
        start: start.clone(),
        operator_id: "operator".into(),
        communication_tag: None,
        source_run: None,
        seats: vec![SeatingChange::Add {
            role: role.clone(),
            member: lead.clone(),
            binding: seat.clone(),
        }],
    };
    let recorded = lifecycle
        .start_with_seating(&first, initial.clone(), |_| true)
        .await
        .unwrap();
    let coordinator = RunPrincipal {
        placement_event: None,
        run: source.clone(),
        member: lead,
        role,
        binding: seat,
    };
    let follow_on = coordinator
        .authorize_start(&start.definition.id, Some(&recorded.projection))
        .unwrap();

    let next = RunId("next".into());
    let continued = SeatingCommand {
        run: &next,
        command_id: "follow-on",
        occurred_at: 2,
        actor: &follow_on.actor,
    };
    let next_seating = InitialSeating {
        source_run: Some(source),
        ..initial
    };
    let rejected = SeatingCommand {
        actor: &operator_actor,
        ..continued
    };
    assert_eq!(
        lifecycle
            .start_with_seating(&rejected, next_seating.clone(), |_| true)
            .await,
        Err(LedgerError::RunActorRequired),
    );
    let next_run = lifecycle
        .start_with_seating(&continued, next_seating, |_| true)
        .await
        .unwrap();
    assert_eq!(
        next_run.projection.operator_id(),
        Some(follow_on.operator_id.as_str())
    );
    let ledger = storage.read_run_events(&next).await.unwrap();
    assert_eq!(ledger[0].seating_actor.as_ref(), Some(&follow_on.actor));
}
