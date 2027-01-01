use std::{
    collections::BTreeMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use azami_application::{LoadRunError, RunLifecycle};
use azami_formation::{
    FormationDefinition, MemberId, ReplayError, RoleId, RunEvent, RunId, RunStart, RunTransition,
    SeatBinding,
};
use azami_storage::{LedgerActor, LedgerEvent, MigrationMode, NewLedgerEvent, Storage};

#[tokio::test]
async fn loads_a_run_from_stored_start_and_seating_events() {
    let directory = tempfile::tempdir().unwrap();
    let url = format!(
        "sqlite://{}?mode=rwc",
        directory.path().join("ledger.db").display()
    );
    let storage = Arc::new(Storage::connect(&url).await.unwrap());
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap();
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
        enrolled_create: None,
    };
    let actor = azami_formation::SeatingActor::Operator {
        operator_id: "fixture".into(),
    };
    let binding = SeatBinding {
        node_id: "fixture-node".into(),
        window_id: None,
        pane_id: "fixture-pane".into(),
        session_id: "fixture-session".into(),
    };
    lifecycle
        .start_with_seating(
            &azami_storage::SeatingCommand {
                run: &run,
                command_id: "start",
                occurred_at: 0,
                actor: &actor,
            },
            azami_application::InitialSeating {
                start: start.clone(),
                operator_id: "fixture".into(),
                communication_tag: None,
                source_run: None,
                seats: vec![azami_formation::SeatingChange::Add {
                    role: role.clone(),
                    member: member.clone(),
                    binding,
                }],
            },
            |_| true,
        )
        .await
        .unwrap();

    let projection = lifecycle.load_run(&run).await.unwrap().unwrap();
    assert_eq!(projection.id(), &run);
    assert_eq!(projection.start_facts(), &start);
    assert_eq!(projection.occupant(&role), Some(&member));

    let incomplete_run = RunId("incomplete-run".into());
    let mut orphan = event(
        &incomplete_run,
        "orphan-seat",
        RunTransition::IssueTask {
            by: member.clone(),
            task: azami_formation::Task {
                id: azami_formation::TaskId("orphan".into()),
                member,
                summary: "Read the orphan Task".into(),
                touching: vec![],
                acceptance: vec![],
            },
        },
    );
    orphan.command_id = None;
    azami_storage::test_fixtures::seed_unkeyed_event(&storage, &orphan)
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
        command_id: Some(id.into()),
        causation_id: None,
        event: RunEvent {
            run: run.clone(),
            transition,
        },
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ObservedSeat {
    binding: SeatBinding,
    revision: String,
}

#[tokio::test]
async fn replays_an_atomic_swap_and_retries_it_after_reopening_the_ledger() {
    let observed = |pane: &str, session: &str| ObservedSeat {
        binding: SeatBinding {
            window_id: None,
            node_id: "test-node".into(),
            pane_id: pane.into(),
            session_id: session.into(),
        },
        revision: format!("current-{pane}"),
    };
    let sessions = [
        observed("lead-pane", "lead-session"),
        observed("worker-pane", "worker-session"),
    ];
    let snapshot_events = exercise_atomic_swap(&sessions, |node, pane| {
        sessions
            .iter()
            .find(|observation| {
                observation.binding.node_id == node && observation.binding.pane_id == pane
            })
            .cloned()
    })
    .await;

    // An indexed provider returns the same normalized observations without scanning a snapshot.
    let index: BTreeMap<_, _> = sessions
        .iter()
        .map(|observation| {
            let binding = &observation.binding;
            (
                (binding.node_id.as_str(), binding.pane_id.as_str()),
                observation,
            )
        })
        .collect();
    let indexed_events = exercise_atomic_swap(&sessions, |node, pane| {
        index.get(&(node, pane)).copied().cloned()
    })
    .await;

    assert_eq!(snapshot_events, indexed_events);
}

async fn exercise_atomic_swap(
    current: &[ObservedSeat; 2],
    provider_observation: impl Fn(&str, &str) -> Option<ObservedSeat> + Sync,
) -> Vec<LedgerEvent> {
    use azami_application::{InitialSeating, SeatingCommand};
    use azami_formation::{SeatingActor, SeatingChange, SeatingError};
    use azami_storage::LedgerError;

    let directory = tempfile::tempdir().unwrap();
    let url = format!(
        "sqlite://{}?mode=rwc",
        directory.path().join("swap.db").display()
    );
    let storage = Arc::new(Storage::connect(&url).await.unwrap());
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let reader = storage.register_ledger_reader().await.unwrap();
    let lifecycle = RunLifecycle::new(Arc::clone(&storage));
    let run = RunId("seating-run".into());
    let coordinator = RoleId("coordinator".into());
    let worker = RoleId("worker".into());
    let lead = MemberId("lead".into());
    let reviewer = MemberId("reviewer".into());
    let [lead_seat, worker_seat] = current;
    let replaced = AtomicBool::new(false);
    let lookup = |node: &str, pane: &str| {
        let mut observation = provider_observation(node, pane)?;
        if pane == "worker-pane" && replaced.load(Ordering::Relaxed) {
            observation.revision = "new-worker-observation".into();
        }
        (observation.binding.node_id == node
            && observation.binding.pane_id == pane
            && !observation.binding.session_id.is_empty()
            && !observation.revision.is_empty())
        .then_some(observation)
    };
    assert_eq!(lookup("test-node", "lead-pane"), Some(lead_seat.clone()));
    assert_eq!(lookup("other-node", "lead-pane"), None);
    let verified = |binding: &SeatBinding| {
        lookup(&binding.node_id, &binding.pane_id)
            .is_some_and(|value| current.contains(&value) && value.binding == *binding)
    };
    let start = RunStart {
        definition: FormationDefinition::from_toml(
            "version = 1\nid = 'team'\ncoordinator = 'coordinator'\n[[roles]]\nid = 'coordinator'\n[[roles]]\nid = 'worker'\n[[roles]]\nid = 'observer'\n",
        ).unwrap(),
        definition_digest: "fixture-digest".into(),
        azami_version: "0.0.1".into(),
        policy_version: "1".into(),
        enrolled_create: None,
    };
    let actor = SeatingActor::Operator {
        operator_id: "operator".into(),
    };
    let begin = SeatingCommand {
        run: &run,
        command_id: "start",
        occurred_at: 1,
        actor: &actor,
    };
    let first = lifecycle
        .start_with_seating(
            &begin,
            InitialSeating {
                start,
                operator_id: "operator".into(),
                communication_tag: None,
                source_run: None,
                seats: vec![
                    SeatingChange::Add {
                        role: coordinator.clone(),
                        member: lead.clone(),
                        binding: lead_seat.binding.clone(),
                    },
                    SeatingChange::Add {
                        role: worker.clone(),
                        member: reviewer.clone(),
                        binding: worker_seat.binding.clone(),
                    },
                ],
            },
            verified,
        )
        .await
        .unwrap();
    let command = SeatingCommand {
        command_id: "swap",
        ..begin
    };
    let swap = [
        SeatingChange::Reseat {
            source: coordinator.clone(),
            destination: worker.clone(),
            member: lead.clone(),
            binding: lead_seat.binding.clone(),
        },
        SeatingChange::Reseat {
            source: worker.clone(),
            destination: coordinator.clone(),
            member: reviewer.clone(),
            binding: worker_seat.binding.clone(),
        },
    ];
    let before_events = storage.read_run_events(&run).await.unwrap();
    let cases = [
        (vec![swap[0].clone()], SeatingError::OccupiedRole, 0),
        (
            vec![SeatingChange::Vacate {
                role: coordinator.clone(),
                member: lead.clone(),
            }],
            SeatingError::CoordinatorRequired,
            0,
        ),
        (
            vec![swap[0].clone(), swap[1].clone(), swap[0].clone()],
            SeatingError::Conflict,
            2,
        ),
        (
            vec![SeatingChange::Add {
                role: RoleId("observer".into()),
                member: MemberId("observer".into()),
                binding: lead_seat.binding.clone(),
            }],
            SeatingError::IneligibleSession,
            0,
        ),
    ];
    for (changes, reason, index) in cases {
        let result = lifecycle
            .apply_seating_plan(
                &command,
                &first.projection.seating_revision(&changes),
                &changes,
                verified,
            )
            .await;
        assert!(matches!(result, Err(LedgerError::InvalidSeatingPlan(error))
            if error.reason == reason && error.entry == Some(index)));
        assert_eq!(storage.read_run_events(&run).await.unwrap(), before_events);
    }

    let revision = first.projection.seating_revision(&swap);
    replaced.store(true, Ordering::Relaxed);
    assert_eq!(
        lifecycle
            .apply_seating_plan(&command, &revision, &swap, verified)
            .await,
        Err(LedgerError::TargetSessionIneligible)
    );
    assert_eq!(storage.read_run_events(&run).await.unwrap(), before_events);
    replaced.store(false, Ordering::Relaxed);
    let applied = lifecycle
        .apply_seating_plan(&command, &revision, &swap, verified)
        .await
        .unwrap();
    assert_eq!(applied.projection.occupant(&coordinator), Some(&reviewer));
    assert_eq!(applied.projection.occupant(&worker), Some(&lead));
    assert_eq!(
        applied.projection.seat_binding(&reviewer),
        Some(&worker_seat.binding)
    );
    assert_eq!(
        applied.projection.seat_binding(&lead),
        Some(&lead_seat.binding)
    );
    let saved = storage.read_run_events(&run).await.unwrap();
    assert_eq!(saved.len(), before_events.len() + 3);
    reader.retire().await.unwrap();
    drop(reader);
    drop(lifecycle);
    drop(storage);

    let storage = Arc::new(Storage::connect(&url).await.unwrap());
    let reopened = RunLifecycle::new(Arc::clone(&storage));
    assert_eq!(
        reopened.load_run(&run).await.unwrap(),
        Some(applied.projection.clone())
    );
    let retry = reopened
        .apply_seating_plan(&command, &revision, &swap, |_| {
            panic!("a committed retry must not consult live observations")
        })
        .await
        .unwrap();
    assert_eq!(retry, applied);
    assert_eq!(storage.read_run_events(&run).await.unwrap(), saved);
    saved
}

#[tokio::test]
async fn commits_initial_seats_and_rejects_an_addition_to_an_occupied_role() {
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
        window_id: None,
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
        enrolled_create: None,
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
    let _reader = storage.register_ledger_reader().await.unwrap();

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
    let occupied = SeatingCommand {
        command_id: "occupied-command",
        ..plan
    };
    assert!(matches!(
        lifecycle
            .apply_seating_plan(&occupied, &revision, &changes, |seat| seat.session_id
                == "work-session")
            .await,
        Err(LedgerError::InvalidSeatingPlan(error))
            if error.reason == azami_formation::SeatingError::OccupiedRole
                && error.role.as_ref() == Some(&worker)
    ));
    assert_eq!(storage.read_run_events(&run).await.unwrap().len(), 5);
    assert_eq!(
        lifecycle.load_run(&run).await.unwrap(),
        Some(applied.projection.clone())
    );

    use azami_formation::{Task, TaskId};
    let task = TaskId("open-work".into());
    let successor = MemberId("successor".into());
    let transfer = [SeatingChange::Transfer {
        role: worker.clone(),
        outgoing: worker_member.clone(),
        successor: successor.clone(),
        binding: binding("replacement", "replacement-session"),
        tasks: vec![task.clone()],
    }];
    let before_work = applied.projection.seating_revision(&transfer);
    storage
        .append_run_command(&[event(
            &run,
            "issue-work",
            RunTransition::IssueTask {
                by: leader.clone(),
                task: Task {
                    id: task.clone(),
                    member: worker_member,
                    summary: "Review the change".into(),
                    touching: vec![],
                    acceptance: vec!["Record the result".into()],
                },
            },
        )])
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
        transferred.projection.task(&task).unwrap().task().member,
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

#[tokio::test]
async fn reopens_the_run_and_retries_commands_after_losing_the_assignment_reply() {
    use azami_application::{
        InitialSeating, RunCommand, RunCommandError, RunPrincipal, SeatingCommand,
    };
    use azami_formation::{
        ReportId, ReportKind, SeatBinding, SeatingActor, SeatingChange, Task, TaskId,
    };
    use azami_storage::LedgerError;

    let directory = tempfile::tempdir().unwrap();
    let url = format!(
        "sqlite://{}?mode=rwc",
        directory.path().join("lifecycle.db").display()
    );
    let run = RunId("acceptance-run".into());
    let coordinator = RoleId("coordinator".into());
    let reviewer = RoleId("reviewer".into());
    let leader = MemberId("leader".into());
    let member = MemberId("reviewer".into());
    let binding = |name: &str| SeatBinding {
        window_id: None,
        node_id: "local".into(),
        pane_id: format!("pane-{name}"),
        session_id: format!("session-{name}"),
    };
    let principal = |role: &RoleId, member: &MemberId, name: &str| RunPrincipal::Member {
        placement_event: None,
        run: run.clone(),
        role: role.clone(),
        member: member.clone(),
        binding: binding(name),
    };
    let leader_principal = principal(&coordinator, &leader, "lead");
    let reviewer_principal = principal(&reviewer, &member, "review");
    let task = Task {
        id: TaskId("acceptance-assignment".into()),
        member: member.clone(),
        summary: "Check the interrupted command".into(),
        touching: vec![],
        acceptance: vec!["The committed command can be retried".into()],
    };
    let create_task = RunCommand {
        run: &run,
        command_id: "assign",
        occurred_at: 2,
    };

    let saved = {
        let storage = Arc::new(Storage::connect(&url).await.unwrap());
        storage.migrate(MigrationMode::Explicit).await.unwrap();
        let reader = storage.register_ledger_reader().await.unwrap();
        let lifecycle = RunLifecycle::new(Arc::clone(&storage));
        let actor = SeatingActor::Operator {
            operator_id: "operator".into(),
        };
        lifecycle.start_with_seating(
            &SeatingCommand { run: &run, command_id: "start", occurred_at: 1, actor: &actor },
            InitialSeating {
                start: RunStart {
                    definition: FormationDefinition::from_toml(
                        "version = 1\nid = 'team'\ncoordinator = 'coordinator'\n[[roles]]\nid = 'coordinator'\n[[roles]]\nid = 'reviewer'\n",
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
                    SeatingChange::Add { role: coordinator, member: leader.clone(), binding: binding("lead") },
                    SeatingChange::Add { role: reviewer, member: member.clone(), binding: binding("review") },
                ],
            },
            |seat| [binding("lead"), binding("review")].contains(seat),
        ).await.unwrap();
        // The application commits the command, then the caller loses its reply.
        // Native handoff and Delivery Receipts belong to the live host exercise.
        drop(
            lifecycle
                .create_task(&create_task, &leader_principal, task.clone())
                .await
                .unwrap(),
        );
        let saved = storage.read_run_events(&run).await.unwrap();
        reader.retire().await.unwrap();
        saved
    };

    let storage = Arc::new(Storage::connect(&url).await.unwrap());
    let lifecycle = RunLifecycle::new(Arc::clone(&storage));
    let recovered = lifecycle.load_run(&run).await.unwrap().unwrap();
    assert_eq!(recovered.id(), &run);
    assert_eq!(recovered.seat_binding(&member), Some(&binding("review")));
    assert_eq!(recovered.task(&task.id).unwrap().task(), &task);
    let retry = lifecycle
        .create_task(&create_task, &leader_principal, task.clone())
        .await
        .unwrap();
    let recorded = saved.last().unwrap();
    assert_eq!(
        recorded.entry.command_id.as_deref(),
        Some(create_task.command_id)
    );
    assert_eq!(retry.sequences, [recorded.sequence]);
    assert_eq!(retry.projection, recovered);
    assert_eq!(storage.read_run_events(&run).await.unwrap(), saved);

    let report = RunCommand {
        run: &run,
        command_id: "report",
        occurred_at: 3,
    };
    let result_id = ReportId("result".into());
    let result = lifecycle
        .report_with_notification(
            &report,
            &reviewer_principal,
            &task.id,
            result_id.clone(),
            ReportKind::Result,
            "Fixture report",
        )
        .await
        .map(|(result, _)| result)
        .unwrap();
    let end = RunCommand {
        run: &run,
        command_id: "end",
        occurred_at: 5,
    };
    assert!(matches!(
        lifecycle
            .end_with_entry(&end, &leader_principal, None, None)
            .await,
        Err(RunCommandError::Ledger(LedgerError::RunHasOpenTasks))
    ));
    let mut close = event(
        &run,
        "close",
        RunTransition::CloseTask {
            by: leader.clone(),
            task: task.id.clone(),
        },
    );
    close.occurred_at = 4;
    close.actor.member = Some(leader);
    // Coordinator acceptance currently enters this fixture at the ledger boundary.
    storage
        .append_run_command(std::slice::from_ref(&close))
        .await
        .unwrap();
    let reader = storage.register_ledger_reader().await.unwrap();
    let ended = lifecycle
        .end_with_entry(&end, &leader_principal, None, None)
        .await
        .unwrap();
    assert!(ended.projection.is_ended());
    assert!(ended.projection.task(&task.id).unwrap().is_closed());
    let terminal_history = storage.read_run_events(&run).await.unwrap();
    assert_eq!(terminal_history.len(), saved.len() + 3);
    reader.retire().await.unwrap();
    drop(reader);
    drop(lifecycle);
    drop(storage);

    let storage = Arc::new(Storage::connect(&url).await.unwrap());
    let lifecycle = RunLifecycle::new(Arc::clone(&storage));
    assert_eq!(
        lifecycle.load_run(&run).await.unwrap(),
        Some(ended.projection.clone())
    );
    assert_eq!(
        lifecycle
            .report_with_notification(
                &report,
                &reviewer_principal,
                &task.id,
                result_id,
                ReportKind::Result,
                "Fixture report"
            )
            .await
            .map(|(result, _)| result)
            .unwrap(),
        result
    );
    assert_eq!(
        lifecycle
            .end_with_entry(&end, &leader_principal, None, None)
            .await
            .unwrap(),
        ended
    );
    assert_eq!(
        storage.read_run_events(&run).await.unwrap(),
        terminal_history
    );
}
