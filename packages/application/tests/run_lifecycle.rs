use std::sync::Arc;

use azami_application::{LoadRunError, RunLifecycle};
use azami_formation::{
    FormationDefinition, MemberId, ReplayError, RoleId, RunEvent, RunId, RunStart, RunTransition,
};
use azami_storage::{LedgerActor, MigrationMode, NewLedgerEvent, Storage};

#[tokio::test]
async fn loads_a_run_from_stored_start_and_seating_events() {
    let directory = tempfile::tempdir().unwrap();
    let url = format!(
        "sqlite://{}?mode=rwc",
        directory.path().join("ledger.db").display()
    );
    let storage = Arc::new(Storage::connect(&url).await.unwrap());
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let lifecycle = RunLifecycle::new(Arc::clone(&storage));
    let run = RunId("run-1".into());
    let role = RoleId("coordinator".into());
    let member = MemberId("member-1".into());

    assert!(lifecycle.load_run(&run).await.unwrap().is_none());

    let definition = FormationDefinition::from_toml(
        "version = 1\nid = 'team'\ncoordinator = 'coordinator'\n[[roles]]\nid = 'coordinator'\n",
    )
    .unwrap();
    let start = RunStart {
        definition,
        definition_digest: "fixture-digest".into(),
        azami_version: "0.0.1".into(),
        policy_version: "1".into(),
    };
    for (event_id, transition) in [
        ("start", RunTransition::Start(start.clone())),
        (
            "seat",
            RunTransition::SeatMember {
                member: member.clone(),
                role: role.clone(),
            },
        ),
    ] {
        storage
            .append_run_event(&event(&run, event_id, transition))
            .await
            .unwrap();
    }

    let projection = lifecycle.load_run(&run).await.unwrap().unwrap();
    assert_eq!(projection.id(), &run);
    assert_eq!(projection.start_facts(), &start);
    assert_eq!(projection.occupant(&role), Some(&member));

    let incomplete_run = RunId("incomplete-run".into());
    storage
        .append_run_event(&event(
            &incomplete_run,
            "orphan-seat",
            RunTransition::SeatMember { member, role },
        ))
        .await
        .unwrap();
    assert!(matches!(
        lifecycle.load_run(&incomplete_run).await,
        Err(LoadRunError::InvalidHistory(ReplayError::MissingStart))
    ));
}

fn event(run: &RunId, id: &str, transition: RunTransition) -> NewLedgerEvent {
    NewLedgerEvent {
        event_id: id.into(),
        occurred_at: 0,
        source_at: None,
        actor: LedgerActor::default(),
        node_id: None,
        command_id: None,
        causation_id: None,
        event: RunEvent {
            run: run.clone(),
            transition,
        },
    }
}

#[test]
fn applies_a_seating_swap_atomically() {
    use azami_formation::{Run, SeatBinding, SeatingChange, SeatingError};

    let coordinator = RoleId("coordinator".into());
    let worker = RoleId("worker".into());
    let lead = MemberId("lead".into());
    let reviewer = MemberId("reviewer".into());
    let binding = |pane: &str, session: &str| SeatBinding {
        node_id: "test-node".into(),
        pane_id: pane.into(),
        session_id: session.into(),
    };
    let lead_binding = binding("lead-pane", "lead-session");
    let reviewer_binding = binding("worker-pane", "worker-session");
    let definition = FormationDefinition::from_toml(
        "version = 1\nid = 'team'\ncoordinator = 'coordinator'\n[[roles]]\nid = 'coordinator'\n[[roles]]\nid = 'worker'\n",
    )
    .unwrap();
    let mut run = Run::start(
        RunId("seating-run".into()),
        RunStart {
            definition,
            definition_digest: "fixture-digest".into(),
            azami_version: "0.0.1".into(),
            policy_version: "1".into(),
        },
    )
    .unwrap();

    let seats = [
        SeatingChange::Add {
            role: coordinator.clone(),
            member: lead.clone(),
            binding: lead_binding.clone(),
        },
        SeatingChange::Add {
            role: worker.clone(),
            member: reviewer.clone(),
            binding: reviewer_binding.clone(),
        },
    ];
    run.apply_seating_plan(&seats).unwrap();
    let before = run.clone();

    let swap = [
        SeatingChange::Reseat {
            source: coordinator.clone(),
            destination: worker.clone(),
            member: lead.clone(),
            binding: lead_binding,
        },
        SeatingChange::Reseat {
            source: worker.clone(),
            destination: coordinator.clone(),
            member: reviewer.clone(),
            binding: reviewer_binding.clone(),
        },
    ];
    assert_eq!(
        run.apply_seating_plan(&swap[..1]).unwrap_err().reason,
        SeatingError::OccupiedRole
    );
    assert_eq!(run, before);

    run.apply_seating_plan(&swap).unwrap();
    assert_eq!(run.occupant(&coordinator), Some(&reviewer));
    assert_eq!(run.occupant(&worker), Some(&lead));
    assert_eq!(run.seat_binding(&reviewer), Some(&reviewer_binding));
}

#[tokio::test]
async fn commits_initial_seats_and_rejects_a_stale_plan() {
    use azami_application::{InitialSeating, SeatingCommand};
    use azami_formation::{SeatBinding, SeatingActor, SeatingChange};
    use azami_storage::LedgerError;

    let directory = tempfile::tempdir().unwrap();
    let url = format!(
        "sqlite://{}?mode=rwc",
        directory.path().join("state.db").display()
    );
    let storage = Arc::new(Storage::connect(&url).await.unwrap());
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let lifecycle = RunLifecycle::new(Arc::clone(&storage));
    let run = RunId("seat-plan-run".into());
    let coordinator = RoleId("coordinator".into());
    let worker = RoleId("worker".into());
    let leader = MemberId("leader".into());
    let worker_member = MemberId("worker-member".into());
    let actor = SeatingActor::Operator {
        operator_id: "operator".into(),
    };
    let binding = |pane: &str, session: &str| SeatBinding {
        node_id: "node".into(),
        pane_id: pane.into(),
        session_id: session.into(),
    };
    let start = RunStart {
        definition: FormationDefinition::from_toml(
            "version = 1\nid = 'team'\ncoordinator = 'coordinator'\n[[roles]]\nid = 'coordinator'\n[[roles]]\nid = 'worker'\n[[roles]]\nid = 'reviewer'\n",
        ).unwrap(),
        definition_digest: "fixture-digest".into(),
        azami_version: "0.0.1".into(),
        policy_version: "1".into(),
    };
    let begin = SeatingCommand {
        run: &run,
        command_id: "start-command",
        occurred_at: 1,
        actor: &actor,
    };
    let initial = InitialSeating {
        start,
        operator_id: "operator".into(),
        communication_tag: Some("en".into()),
        source_run: None,
        seats: vec![
            SeatingChange::Add {
                role: RoleId("reviewer".into()),
                member: MemberId("reviewer-member".into()),
                binding: binding("reviewer-pane", "reviewer-session"),
            },
            SeatingChange::Add {
                role: coordinator.clone(),
                member: leader.clone(),
                binding: binding("first", "lead-session"),
            },
        ],
    };
    assert_eq!(
        lifecycle
            .start_with_seating(&begin, initial.clone(), |_| true)
            .await,
        Err(LedgerError::EventKindUnavailable)
    );
    assert!(storage.read_run_events(&run).await.unwrap().is_empty());
    let _reader = storage.register_ledger_reader().await.unwrap().unwrap();

    let first = lifecycle
        .start_with_seating(&begin, initial.clone(), |seat| {
            matches!(
                seat.session_id.as_str(),
                "lead-session" | "reviewer-session"
            )
        })
        .await
        .unwrap();
    assert_eq!(first.sequences.len(), 3);
    assert_eq!(first.projection.occupant(&coordinator), Some(&leader));
    assert_eq!(first.projection.communication_tag(), Some("en"));
    assert_eq!(
        lifecycle
            .start_with_seating(&begin, initial, |_| panic!("retry consulted live state"))
            .await
            .unwrap(),
        first
    );
    let rows = storage.read_run_events(&run).await.unwrap();
    assert!(matches!(
        &rows[1].entry.event.transition,
        RunTransition::ChangeSeat(SeatingChange::Add { role, .. }) if role == &coordinator
    ));
    assert!(
        rows.iter()
            .all(|row| row.seating_actor.as_ref() == Some(&actor))
    );

    let add = SeatingChange::Add {
        role: worker.clone(),
        member: worker_member.clone(),
        binding: binding("second", "work-session"),
    };
    let changes = [add];
    let revision = first.projection.seating_revision(&changes);
    let plan = SeatingCommand {
        command_id: "add-command",
        ..begin
    };
    let applied = lifecycle
        .apply_seating_plan(&plan, &revision, &changes, |seat| {
            seat.session_id == "work-session"
        })
        .await
        .unwrap();
    assert_eq!(applied.projection.occupant(&worker), Some(&worker_member));
    let stale = SeatingCommand {
        command_id: "stale-command",
        ..plan
    };
    assert_eq!(
        lifecycle
            .apply_seating_plan(&stale, &revision, &changes, |seat| seat.session_id
                == "work-session")
            .await,
        Err(LedgerError::SeatingPlanStale {
            current_revision: applied.projection.seating_revision(&changes),
        })
    );
    assert_eq!(storage.read_run_events(&run).await.unwrap().len(), 5);
    assert_eq!(
        lifecycle.load_run(&run).await.unwrap(),
        Some(applied.projection.clone())
    );

    use azami_formation::{Assignment, AssignmentId};
    let assignment = AssignmentId("open-work".into());
    let successor = MemberId("successor".into());
    let transfer = [SeatingChange::Transfer {
        role: worker.clone(),
        outgoing: worker_member.clone(),
        successor: successor.clone(),
        binding: binding("replacement", "replacement-session"),
        assignments: vec![assignment.clone()],
    }];
    let before_work = applied.projection.seating_revision(&transfer);
    storage
        .append_run_event(&event(
            &run,
            "issue-work",
            RunTransition::IssueAssignment {
                by: leader.clone(),
                assignment: Assignment {
                    id: assignment.clone(),
                    member: worker_member,
                    summary: "Review the change".into(),
                    touching: vec![],
                    acceptance: vec!["Record the result".into()],
                },
            },
        ))
        .await
        .unwrap();
    let with_work = lifecycle.load_run(&run).await.unwrap().unwrap();
    let transfer_revision = with_work.seating_revision(&transfer);
    assert_ne!(transfer_revision, before_work);
    assert_eq!(
        with_work.seating_revision(&changes),
        applied.projection.seating_revision(&changes)
    );

    let coordinator_actor = |session_id: &str| SeatingActor::Member {
        member: leader.clone(),
        role: coordinator.clone(),
        session_id: session_id.into(),
    };
    let former_session = coordinator_actor("former-lead-session");
    let unauthorized = SeatingCommand {
        command_id: "unauthorized-transfer",
        actor: &former_session,
        ..plan
    };
    assert_eq!(
        lifecycle
            .apply_seating_plan(&unauthorized, &transfer_revision, &transfer, |_| {
                panic!("the Member's authority must be checked before observations")
            })
            .await,
        Err(LedgerError::RunActorRequired)
    );

    let current_coordinator = coordinator_actor("lead-session");
    let transfer_command = SeatingCommand {
        command_id: "transfer-command",
        actor: &current_coordinator,
        ..plan
    };
    assert_eq!(
        lifecycle
            .apply_seating_plan(
                &transfer_command,
                &transfer_revision,
                &transfer,
                |seat| seat.session_id == "superseded-session"
            )
            .await,
        Err(LedgerError::TargetSessionIneligible)
    );
    assert_eq!(storage.read_run_events(&run).await.unwrap().len(), 6);

    let transferred = lifecycle
        .apply_seating_plan(&transfer_command, &transfer_revision, &transfer, |seat| {
            seat.session_id == "replacement-session"
        })
        .await
        .unwrap();
    assert_eq!(transferred.sequences.len(), 3);
    assert_eq!(transferred.projection.occupant(&worker), Some(&successor));
    let events = storage.read_run_events(&run).await.unwrap();
    assert!(
        events[events.len() - 3..]
            .iter()
            .all(|event| event.seating_actor.as_ref() == Some(&current_coordinator))
    );
    assert!(matches!(
        &events.last().unwrap().entry.event.transition,
        RunTransition::SeatingHandover { by: Some(member), .. } if member == &leader
    ));
    assert_eq!(
        transferred
            .projection
            .assignment(&assignment)
            .unwrap()
            .assignment()
            .member,
        successor
    );
    assert_eq!(
        lifecycle
            .apply_seating_plan(
                &transfer_command,
                &transfer_revision,
                &transfer,
                |_| panic!("retry consulted live state")
            )
            .await
            .unwrap(),
        transferred
    );
    assert_eq!(
        lifecycle.load_run(&run).await.unwrap(),
        Some(transferred.projection)
    );
}
