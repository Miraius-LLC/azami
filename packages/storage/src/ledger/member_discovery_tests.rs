use super::*;

#[tokio::test]
async fn sqlite_member_discovery_is_complete_scoped_and_read_only() {
    let storage = Storage::connect("sqlite://:memory:").await.unwrap();
    contract(storage).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_member_discovery_is_complete_scoped_and_read_only() {
    let url = crate::test_postgres_url("AZAMI_TEST_POSTGRES_URL").unwrap();
    let control = Storage::connect(&url).await.unwrap();
    let Pool::Postgres(pool) = &control.pool else {
        unreachable!()
    };
    sqlx::query("CREATE SCHEMA azami_member_discovery")
        .execute(pool)
        .await
        .unwrap();
    let options = url
        .parse::<sqlx::postgres::PgConnectOptions>()
        .unwrap()
        .options([("search_path", "azami_member_discovery")]);
    #[expect(
        clippy::disallowed_methods,
        reason = "Storage test uses an isolated disposable schema."
    )]
    let fixture = sqlx::PgPool::connect_with(options).await.unwrap();
    contract(Storage {
        pool: Pool::Postgres(fixture),
    })
    .await;
    sqlx::query("DROP SCHEMA azami_member_discovery CASCADE")
        .execute(pool)
        .await
        .unwrap();
}

async fn contract(storage: Storage) {
    storage
        .migrate(crate::MigrationMode::Explicit)
        .await
        .unwrap();
    let origin = "https://discovery.example.test";
    let digest = [43; 32];
    storage
        .create_worker_pairing(
            "node",
            origin,
            &[42; 32],
            std::time::Duration::from_secs(60),
        )
        .await
        .unwrap();
    storage
        .redeem_worker_pairing(origin, &[42; 32], &digest)
        .await
        .unwrap();
    let binding = SeatBinding {
        node_id: "node".into(),
        pane_id: "pane".into(),
        session_id: "session".into(),
    };
    let read = || storage.discover_member_seats(&binding, origin, &digest, || Ok(()));
    assert!(read().await.unwrap().is_empty());
    seed(&storage, "first", &binding, false).await;
    assert_eq!(read().await.unwrap().len(), 1);
    seed(&storage, "second", &binding, false).await;
    seed(&storage, "ended", &binding, true).await;
    let other = SeatBinding {
        node_id: "other-node".into(),
        ..binding.clone()
    };
    seed(&storage, "other", &other, false).await;
    let snapshot = storage.read_team_directory_snapshot().await.unwrap();
    assert_eq!(
        snapshot
            .iter()
            .map(|run| run.id().0.as_str())
            .collect::<Vec<_>>(),
        ["ended", "first", "other", "second"]
    );
    assert!(snapshot[0].is_ended());
    assert_eq!(snapshot[1].operator_id(), Some("operator"));

    let before = storage
        .read_run_events(&RunId("first".into()))
        .await
        .unwrap();
    let seats = read().await.unwrap();
    assert_eq!(
        seats
            .iter()
            .map(|seat| seat.run.0.as_str())
            .collect::<Vec<_>>(),
        ["first", "second"]
    );
    assert!(
        seats
            .iter()
            .all(|seat| seat.member.0 == "member" && seat.role.0 == "lead")
    );
    assert_eq!(
        storage
            .read_run_events(&RunId("first".into()))
            .await
            .unwrap(),
        before
    );
    // The final observation check is inside the fenced read, including empty sets.
    assert!(matches!(
        storage
            .discover_member_seats(&binding, origin, &digest, || Err(
                LedgerError::SeatBindingChanged
            ))
            .await,
        Err(LedgerError::SeatBindingChanged)
    ));
    assert!(matches!(
        storage
            .discover_member_seats(&other, origin, &digest, || Ok(()))
            .await,
        Err(LedgerError::WorkerCredentialRejected)
    ));
    storage.revoke_worker_registration("node").await.unwrap();
    assert!(matches!(
        read().await,
        Err(LedgerError::WorkerCredentialRejected)
    ));
}

async fn seed(storage: &Storage, id: &str, binding: &SeatBinding, ended: bool) {
    seed_owned(storage, id, "operator", binding, ended).await;
}

async fn seed_owned(storage: &Storage, id: &str, owner: &str, binding: &SeatBinding, ended: bool) {
    let first = include_str!("../../tests/fixtures/ledger-v1.jsonl")
        .lines()
        .next()
        .unwrap();
    let RunTransition::Start(start) = v1::decode(first).unwrap() else {
        unreachable!()
    };
    let actor = SeatingActor::Operator {
        operator_id: owner.into(),
    };
    let mut transitions = vec![
        RunTransition::StartWithSeating {
            start,
            operator_id: owner.into(),
            communication_tag: None,
            source_run: None,
            seats: 1,
        },
        RunTransition::ChangeSeat(SeatingChange::Add {
            role: RoleId("lead".into()),
            member: MemberId("member".into()),
            binding: binding.clone(),
        }),
    ];
    if ended {
        transitions.push(RunTransition::End);
    }
    let mut transaction = storage.begin_ledger_write().await.unwrap();
    for (index, transition) in transitions.into_iter().enumerate() {
        let entry = NewLedgerEvent {
            event_id: format!("{id}-{index}"),
            occurred_at: 1,
            source_at: None,
            actor: LedgerActor::default(),
            node_id: None,
            command_id: Some(id.into()),
            causation_id: None,
            event: RunEvent {
                run: RunId(id.into()),
                transition,
            },
        };
        append(transaction.connection(), &entry, Some(&actor), None, None)
            .await
            .unwrap();
    }
    transaction.finish(Ok(())).await.unwrap();
}

#[tokio::test]
async fn sqlite_team_directory_preserves_owner_node_and_lifecycle_scope() {
    team_directory_contract(Storage::connect("sqlite://:memory:").await.unwrap()).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_team_directory_preserves_owner_node_and_lifecycle_scope() {
    let url = crate::test_postgres_url("AZAMI_TEST_POSTGRES_URL").unwrap();
    let control = Storage::connect(&url).await.unwrap();
    let Pool::Postgres(pool) = &control.pool else {
        unreachable!()
    };
    sqlx::query("CREATE SCHEMA azami_team_directory")
        .execute(pool)
        .await
        .unwrap();
    let options = url
        .parse::<sqlx::postgres::PgConnectOptions>()
        .unwrap()
        .options([("search_path", "azami_team_directory")]);
    #[expect(
        clippy::disallowed_methods,
        reason = "Storage test uses an isolated disposable schema."
    )]
    let fixture = sqlx::PgPool::connect_with(options).await.unwrap();
    team_directory_contract(Storage {
        pool: Pool::Postgres(fixture),
    })
    .await;
    sqlx::query("DROP SCHEMA azami_team_directory CASCADE")
        .execute(pool)
        .await
        .unwrap();
}

async fn team_directory_contract(storage: Storage) {
    storage
        .migrate(crate::MigrationMode::Explicit)
        .await
        .unwrap();
    assert!(
        storage
            .read_team_directory_snapshot()
            .await
            .unwrap()
            .is_empty()
    );
    let mut before = Vec::new();
    for (id, owner, node, ended) in [
        ("a", "alice", "mini", false),
        ("b", "bob", "mini", false),
        ("c", "alice", "dev", false),
        ("d", "alice", "dev", true),
    ] {
        seed_owned(
            &storage,
            id,
            owner,
            &SeatBinding {
                node_id: node.into(),
                pane_id: id.into(),
                session_id: id.into(),
            },
            ended,
        )
        .await;
        before.push(storage.read_run_events(&RunId(id.into())).await.unwrap());
    }
    let snapshot = storage.read_team_directory_snapshot().await.unwrap();
    // Storage must retain every owner's facts for application authorization,
    // including ended Teams needed to reject stale anchor credentials.
    let facts: Vec<_> = snapshot
        .iter()
        .map(|run| {
            let coordinator = run
                .occupant(&run.start_facts().definition.coordinator)
                .unwrap();
            (
                run.id().0.as_str(),
                run.operator_id().unwrap(),
                run.seat_binding(coordinator).unwrap().node_id.as_str(),
                run.is_ended(),
            )
        })
        .collect();
    assert_eq!(
        facts,
        [
            ("a", "alice", "mini", false),
            ("b", "bob", "mini", false),
            ("c", "alice", "dev", false),
            ("d", "alice", "dev", true),
        ]
    );
    for (index, run) in snapshot.iter().enumerate() {
        assert_eq!(
            storage.read_run_events(run.id()).await.unwrap(),
            before[index]
        );
    }
}
