use std::sync::Arc;

use azami_application::{InitialSeating, RunLifecycle, RunPrincipal, SeatingCommand};
use azami_formation::{
    FormationDefinition, MemberId, RoleId, RunId, RunStart, SeatBinding, SeatingActor,
    SeatingChange,
};
use azami_storage::{MigrationMode, Storage};

fn binding(node: &str, pane: &str) -> SeatBinding {
    SeatBinding {
        window_id: None,
        node_id: node.into(),
        pane_id: pane.into(),
        session_id: format!("session-{pane}"),
    }
}

async fn seed(lifecycle: &RunLifecycle, id: &str, owner: &str, node: &str) -> RunPrincipal {
    let run = RunId(id.into());
    let actor = SeatingActor::Operator {
        operator_id: owner.into(),
    };
    let seat = binding(node, id);
    lifecycle.start_with_seating(
        &SeatingCommand { run: &run, command_id: &format!("start-{id}"), occurred_at: 1, actor: &actor },
        InitialSeating {
            start: RunStart {
                definition: FormationDefinition::from_toml("version = 1\nid = 'directory'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n[[roles]]\nid = 'helper'\n").unwrap(),
                definition_digest: "fixture".into(), azami_version: "test".into(), policy_version: "1".into(),
                enrolled_create: None,
            },
            operator_id: owner.into(), communication_tag: None, source_run: None,
            seats: vec![
                SeatingChange::Add { role: RoleId("lead".into()), member: MemberId("leader".into()), binding: seat.clone() },
                SeatingChange::Add { role: RoleId("helper".into()), member: MemberId("helper".into()), binding: binding("helper-node", &format!("helper-{id}")) },
            ],
        }, |_| true,
    ).await.unwrap();
    RunPrincipal::Member {
        placement_event: None,
        run,
        member: MemberId("leader".into()),
        role: RoleId("lead".into()),
        binding: seat,
    }
}

#[tokio::test]
async fn directory_filters_owner_and_coordinator_machine_without_live_workers() {
    let sqlite_fixture = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    check_directory_scope(sqlite_fixture.url()).await;
}

#[tokio::test]
#[ignore = "requires a dedicated disposable PostgreSQL database supplied by CI"]
async fn postgres_directory_filters_owner_and_coordinator_machine() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    check_directory_scope(database.url()).await;
}

async fn check_directory_scope(url: &str) {
    let storage = Arc::new(Storage::connect(url).await.unwrap());
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap();
    let lifecycle = RunLifecycle::new(storage.clone());
    let lead = seed(&lifecycle, "a", "alice", "node-a").await;
    let foreign = seed(&lifecycle, "b", "bob", "node-a").await;
    let remote = seed(&lifecycle, "c", "alice", "node-b").await;
    let alice = RunPrincipal::Operator {
        operator_id: "alice".into(),
    };
    let bob = RunPrincipal::Operator {
        operator_id: "bob".into(),
    };
    for principal in [&alice, &lead, &remote] {
        let rows = lifecycle
            .read_team_directory(principal, None)
            .await
            .unwrap()
            .entries;
        assert_eq!(
            rows.iter()
                .map(|row| row.team_id.as_str())
                .collect::<Vec<_>>(),
            ["a", "c"]
        );
        for (node, team) in [("node-a", "a"), ("node-b", "c")] {
            let rows = lifecycle
                .read_team_directory(principal, Some(node))
                .await
                .unwrap()
                .entries;
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].team_id, team);
            assert_eq!(rows[0].coordinator_node_id.as_deref(), Some(node));
        }
        assert!(
            lifecycle
                .read_team_directory(principal, Some("helper-node"))
                .await
                .unwrap()
                .entries
                .is_empty()
        );
        assert!(
            lifecycle
                .read_team_directory(principal, Some("missing"))
                .await
                .unwrap()
                .entries
                .is_empty()
        );
    }
    for principal in [&bob, &foreign] {
        let rows = lifecycle
            .read_team_directory(principal, None)
            .await
            .unwrap()
            .entries;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].team_id, "b");
    }
    let ordinary = RunPrincipal::Member {
        placement_event: None,
        run: RunId("a".into()),
        member: MemberId("helper".into()),
        role: RoleId("helper".into()),
        binding: binding("helper-node", "helper-a"),
    };
    assert!(
        lifecycle
            .read_team_directory(&ordinary, None)
            .await
            .is_err()
    );
    assert!(
        lifecycle
            .read_team_directory(&RunPrincipal::Worker, None)
            .await
            .is_err()
    );
    assert!(
        lifecycle
            .read_team_directory(
                &RunPrincipal::Operator {
                    operator_id: "".into()
                },
                None
            )
            .await
            .is_err()
    );
    let before = storage.read_run_events(&RunId("a".into())).await.unwrap();
    lifecycle.read_team_directory(&alice, None).await.unwrap();
    assert_eq!(
        before,
        storage.read_run_events(&RunId("a".into())).await.unwrap()
    );
}

#[tokio::test]
async fn directory_context_set_changes_and_ended_teams_are_removed() {
    let sqlite_fixture = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    use azami_application::RunCommand;
    let storage = Arc::new(Storage::connect(sqlite_fixture.url()).await.unwrap());
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap();
    let lifecycle = RunLifecycle::new(storage);
    let lead = seed(&lifecycle, "a", "alice", "node-a").await;
    seed(&lifecycle, "c", "alice", "node-b").await;
    let before = lifecycle.read_team_directory(&lead, None).await.unwrap();
    let actor = SeatingActor::Operator {
        operator_id: "alice".into(),
    };
    let run = RunId("c".into());
    let projection = lifecycle.load_run(&run).await.unwrap().unwrap();
    let changes = [
        SeatingChange::Vacate {
            role: RoleId("lead".into()),
            member: MemberId("leader".into()),
        },
        SeatingChange::Add {
            role: RoleId("lead".into()),
            member: MemberId("replacement".into()),
            binding: binding("node-a", "a"),
        },
    ];
    let revision = projection.seating_revision(&changes);
    lifecycle
        .apply_seating_plan(
            &SeatingCommand {
                run: &run,
                command_id: "replace",
                occurred_at: 2,
                actor: &actor,
            },
            &revision,
            &changes,
            |_| true,
        )
        .await
        .unwrap();
    let after = lifecycle.read_team_directory(&lead, None).await.unwrap();
    assert_ne!(before.context, after.context);
    assert_eq!(after.entries.len(), 2);
    assert!(
        after
            .entries
            .iter()
            .all(|entry| entry.coordinator_node_id.as_deref() == Some("node-a"))
    );
    lifecycle
        .end_with_entry(
            &RunCommand {
                run: &run,
                command_id: "end-c",
                occurred_at: 3,
            },
            &RunPrincipal::Operator {
                operator_id: "alice".into(),
            },
            None,
            None,
        )
        .await
        .unwrap();
    let ended = lifecycle.read_team_directory(&lead, None).await.unwrap();
    assert_eq!(ended.entries.len(), 1);
    assert_ne!(after.context, ended.context);
    let source = RunId("a".into());
    lifecycle
        .end_with_entry(
            &RunCommand {
                run: &source,
                command_id: "end-a",
                occurred_at: 4,
            },
            &RunPrincipal::Operator {
                operator_id: "alice".into(),
            },
            None,
            None,
        )
        .await
        .unwrap();
    assert!(lifecycle.read_team_directory(&lead, None).await.is_err());
}
