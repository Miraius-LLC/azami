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
