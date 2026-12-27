use super::member_entry::{MemberEntryAccess, MemberEntryQuery, MemberReadScope};
use super::*;
use crate::MemberPlacement;

pub(super) mod directory_trial;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sqlite_member_discovery_is_complete_scoped_and_read_only() {
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("placement.sqlite");
    let storage = Storage::connect(&format!("sqlite://{}?mode=rwc", database.display()))
        .await
        .unwrap();
    let Pool::Sqlite(pool) = &storage.pool else {
        unreachable!()
    };
    let mode: String = sqlx::query_scalar("PRAGMA journal_mode = WAL")
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(mode, "wal");
    contract(storage).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_member_discovery_is_complete_scoped_and_read_only() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    let url = database.url().to_owned();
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
    contract(Storage::from_pool(Pool::Postgres(fixture))).await;
    sqlx::query("DROP SCHEMA azami_member_discovery CASCADE")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("CREATE SCHEMA azami_member_discovery_budget")
        .execute(pool)
        .await
        .unwrap();
    let options = url
        .parse::<sqlx::postgres::PgConnectOptions>()
        .unwrap()
        .options([("search_path", "azami_member_discovery_budget")]);
    #[expect(
        clippy::disallowed_methods,
        reason = "Storage test uses an isolated disposable schema."
    )]
    let fixture = sqlx::PgPool::connect_with(options).await.unwrap();
    discovery_exchange_contract(Storage::from_pool(Pool::Postgres(fixture))).await;
    sqlx::query("DROP SCHEMA azami_member_discovery_budget CASCADE")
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
    crate::test_fixtures::seed_enrolled_worker(&storage, "node", origin, &digest)
        .await
        .unwrap();
    let binding = SeatBinding {
        window_id: None,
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
        window_id: None,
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
        ["first", "other", "second"]
    );
    assert_eq!(snapshot[0].operator_id(), Some("operator"));

    let before = storage
        .read_run_events(&RunId("first".into()))
        .await
        .unwrap();
    let writer = storage.begin_ledger_write().await.unwrap();
    let seats = tokio::time::timeout(std::time::Duration::from_secs(3), read())
        .await
        .expect("discovery must finish while the writer fence is held")
        .unwrap();
    writer.finish(Ok(())).await.unwrap();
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
    // The final observation check is inside the snapshot, including empty sets.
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
    committed_history_snapshot_contract(&storage, origin, &digest).await;
    named_report_prepare_history_contract(&storage, origin, &digest, &binding).await;
    member_entry_placement_contract(&storage, origin, &digest).await;
    discovery_integrity_contract(&storage, &binding).await;
    let team = RunId("first".into());
    let placement = storage
        .with_member_entry(
            MemberEntryQuery {
                binding: &binding,
                team: Some(&team),
                team_name: None,
                authorize: None,
                allow_ended_coordinator: false,
                infer_task: false,
            },
            (origin, &digest),
            |mut placements| Ok(placements.remove(0)),
        )
        .await
        .unwrap();
    let ending_team = RunId("second".into());
    let ending_placement = storage
        .with_member_entry(
            MemberEntryQuery {
                binding: &binding,
                team: Some(&ending_team),
                team_name: None,
                authorize: None,
                allow_ended_coordinator: false,
                infer_task: false,
            },
            (origin, &digest),
            |mut placements| Ok(placements.remove(0)),
        )
        .await
        .unwrap();
    let ending = MemberReadScope {
        placement: &ending_placement,
        binding: &binding,
        credential: (origin, &digest),
        proof_access: None,
        confirm_live: &|| {
            tokio::task::block_in_place(|| {
                tokio::runtime::Handle::current().block_on(async {
                    tokio::time::timeout(std::time::Duration::from_secs(3), async {
                        let mut transaction = storage.begin_ledger_write().await.unwrap();
                        append_placement_history(
                            &mut transaction,
                            &ending_team,
                            "end-during-wait",
                            [RunTransition::End],
                        )
                        .await;
                        transaction.finish(Ok(())).await.unwrap();
                    })
                    .await
                    .unwrap();
                });
            });
            Ok(())
        },
    };
    let consumed = std::sync::atomic::AtomicBool::new(false);
    let proof = MemberReadScope {
        proof_access: Some(MemberEntryAccess::ReadSnapshot),
        confirm_live: &|| {
            if consumed.swap(true, std::sync::atomic::Ordering::Relaxed) {
                Err(LedgerError::SeatBindingChanged)
            } else {
                Ok(())
            }
        },
        ..ending
    };
    assert!(
        storage
            .read_member_entry_history(&ending_team, proof)
            .await
            .is_ok()
    );
    assert!(matches!(
        storage.read_member_entry_history(&ending_team, proof).await,
        Err(LedgerError::FormationPreparationRejected)
    ));
    let (snapshot, _) = storage
        .read_member_entry_history(&ending_team, ending)
        .await
        .unwrap();
    assert!(!snapshot.is_ended());
    assert!(matches!(
        storage
            .read_member_entry_history(
                &ending_team,
                MemberReadScope {
                    confirm_live: &|| panic!("ended Team must fail before live confirmation"),
                    ..ending
                }
            )
            .await,
        Err(LedgerError::SeatBindingChanged)
    ));
    assert!(matches!(
        storage
            .read_member_entry_history(
                &ending_team,
                MemberReadScope {
                    confirm_live: &|| panic!("stale proof must fail before it is consumed"),
                    ..proof
                }
            )
            .await,
        Err(LedgerError::FormationPreparationRejected)
    ));
    let scope = MemberReadScope {
        placement: &placement,
        binding: &binding,
        credential: (origin, &digest),
        proof_access: None,
        confirm_live: &|| {
            // Commit independently while the authorization snapshot is still open.
            tokio::task::block_in_place(|| {
                tokio::runtime::Handle::current().block_on(async {
                    tokio::time::timeout(
                        std::time::Duration::from_secs(3),
                        storage.revoke_worker_registration("node"),
                    )
                    .await
                    .unwrap()
                    .unwrap();
                });
            });
            Ok(())
        },
    };
    let (snapshot, events) = storage
        .read_member_entry_history(&team, scope)
        .await
        .unwrap();
    assert_eq!(snapshot.id(), &team);
    assert_eq!(events, before);
    let next = MemberReadScope {
        confirm_live: &|| panic!("revoked scope must fail before live confirmation"),
        ..scope
    };
    assert!(matches!(
        storage.read_member_entry_history(&team, next).await,
        Err(LedgerError::WorkerCredentialRejected)
    ));
    assert!(matches!(
        storage
            .read_member_entry_history(
                &team,
                MemberReadScope {
                    proof_access: Some(MemberEntryAccess::ReadSnapshot),
                    ..next
                }
            )
            .await,
        Err(LedgerError::FormationPreparationRejected)
    ));
    assert!(matches!(
        read().await,
        Err(LedgerError::WorkerCredentialRejected)
    ));
}

async fn named_report_prepare_history_contract(
    storage: &Storage,
    origin: &str,
    digest: &[u8; 32],
    binding: &SeatBinding,
) {
    let name = azami_formation::TeamName::parse("report-prepare").unwrap();
    let team = RunId("report-prepare".into());
    seed_placement(
        storage,
        &team.0,
        "operator",
        Some(name.clone()),
        binding,
        false,
    )
    .await;
    let prepare = || {
        storage.with_member_entry_authority(
            MemberEntryQuery {
                binding,
                team: None,
                team_name: Some(&name),
                authorize: None,
                allow_ended_coordinator: false,
                infer_task: false,
            },
            (origin, digest),
            MemberEntryAccess::SharedReadSnapshot,
            false,
            |_, _| true,
            |placements, _, authorized| {
                assert!(authorized);
                Ok(placements)
            },
        )
    };
    let (cold, statements, rows) = counted_rows(prepare()).await;
    let cold = cold.unwrap();
    assert_eq!(cold.len(), 1);
    assert_eq!(cold[0].seat.run, team);
    assert_eq!((statements, rows), (1, 2));

    let member = MemberId("member".into());
    let task = TaskId("task:report-prepare".into());
    let delivery = DeliveryId("delivery:report-prepare".into());
    super::delivery_scan_tests::append_events(
        storage,
        &team.0,
        binding,
        [
            (
                "report-prepare-issue".into(),
                RunTransition::IssueTask {
                    by: member.clone(),
                    task: Task {
                        id: task.clone(),
                        member,
                        summary: "Check the named Prepare snapshot".into(),
                        touching: vec![],
                        acceptance: vec!["A report arrives after recovery".into()],
                    },
                },
            ),
            (
                delivery.0.clone(),
                RunTransition::RegisterDelivery {
                    delivery: delivery.clone(),
                    task,
                    destination: binding.clone(),
                },
            ),
            (
                "report-prepare-offer".into(),
                RunTransition::ReserveFencedDeliveryOffer {
                    delivery: delivery.clone(),
                    generation: "original".into(),
                    previous_generation: None,
                },
            ),
        ],
    )
    .await;
    let mut skipped = HashSet::new();
    let (scanned, statements, rows) = counted_rows(storage.pending_delivery_reoffers(
        &binding.node_id,
        "replacement",
        0,
        &mut skipped,
    ))
    .await;
    let (_, candidates) = scanned.unwrap();
    assert!(skipped.is_empty());
    assert_eq!(candidates.len(), 1);
    assert_eq!(candidates[0].delivery, delivery);
    assert_eq!((statements, rows), (1, 3));

    let (warm, statements, rows) = counted_rows(prepare()).await;
    assert_eq!(warm.unwrap(), cold);
    assert_eq!((statements, rows), (0, 0));
}

async fn committed_history_snapshot_contract(storage: &Storage, origin: &str, digest: &[u8; 32]) {
    let team = RunId("snapshot-race".into());
    let binding = SeatBinding {
        node_id: "node".into(),
        pane_id: "snapshot-pane".into(),
        session_id: "initial-session".into(),
        window_id: None,
    };
    seed(storage, &team.0, &binding, false).await;
    let placement = MemberPlacement {
        seat: ActiveMemberSeat {
            run: team.clone(),
            team_name: None,
            member: MemberId("member".into()),
            role: RoleId("lead".into()),
        },
        event_id: "snapshot-race-1".into(),
        ended: false,
        inferred_task: None,
    };
    let scope = MemberReadScope {
        placement: &placement,
        binding: &binding,
        credential: (origin, digest),
        confirm_live: &|| Ok(()),
        proof_access: None,
    };
    let inspect = |run: &Run, rows: HistoryEvents<'_>| {
        (run.is_ended(), rows.iter().cloned().collect::<Vec<_>>())
    };
    let prepare = |binding, access| {
        storage.with_member_entry_authority(
            MemberEntryQuery {
                binding,
                team: Some(&team),
                team_name: None,
                authorize: None,
                allow_ended_coordinator: true,
                infer_task: false,
            },
            (origin, digest),
            access,
            false,
            |_, _| true,
            |placements, _, authorized| Ok((placements, authorized)),
        )
    };
    let before = storage.read_run_events(&team).await.unwrap();
    let (cold, _, cold_rows) =
        counted_rows(storage.with_member_read_history(&team, scope, inspect)).await;
    assert_eq!(cold.unwrap(), (false, before.clone()));
    assert_eq!(cold_rows, 2);
    let (warm, statements, warm_rows) =
        counted_rows(storage.with_member_read_history(&team, scope, inspect)).await;
    assert_eq!(warm.unwrap(), (false, before.clone()));
    assert_eq!((statements, warm_rows), (1, 0));
    let proof_consumed = std::sync::atomic::AtomicBool::new(false);
    let fenced = MemberReadScope {
        proof_access: Some(MemberEntryAccess::SharedWriterFence),
        confirm_live: &|| {
            assert!(!proof_consumed.swap(true, std::sync::atomic::Ordering::Relaxed));
            Ok(())
        },
        ..scope
    };
    let (during_list, statements, rows) =
        counted_rows(
            storage.with_member_read_history(&team, fenced, |run, events| {
                assert!(proof_consumed.load(std::sync::atomic::Ordering::Relaxed));
                let mut other_seat = binding.clone();
                other_seat.pane_id = "other-team-pane".into();
                let write = seed(storage, "other-team-during-list", &other_seat, false);
                let committed = tokio::task::block_in_place(|| {
                    tokio::runtime::Handle::current().block_on(async {
                        tokio::time::timeout(std::time::Duration::from_secs(2), write).await
                    })
                });
                (committed, inspect(run, events))
            }),
        )
        .await;
    let (committed, still_visible) = during_list.unwrap();
    committed.expect("another Team must commit while the list is being built");
    assert_eq!(still_visible, (false, before.clone()));
    assert_eq!((statements, rows), (1, 0));

    let (cached, _, rows) =
        counted_rows(prepare(&binding, MemberEntryAccess::SharedReadSnapshot)).await;
    assert_eq!(rows, 0);
    assert_eq!(
        cached,
        prepare(&binding, MemberEntryAccess::ReadSnapshot).await
    );
    assert_eq!(cached.unwrap().0, std::slice::from_ref(&placement));

    let mut older = storage.begin_ledger_history_read().await.unwrap();
    let through = latest_run_sequence(older.connection(), &team)
        .await
        .unwrap()
        .unwrap();
    let moved = SeatBinding {
        session_id: "next-session".into(),
        ..binding.clone()
    };
    let mut writer = storage.begin_ledger_write().await.unwrap();
    assert_eq!(
        writer
            .0
            .current_writer_history(&team)
            .await
            .unwrap()
            .events()
            .iter()
            .count(),
        2
    );
    let (overlap, statements, rows) =
        counted_rows(storage.with_member_read_history(&team, scope, inspect)).await;
    assert_eq!(overlap.unwrap(), (false, before.clone()));
    assert_eq!(
        (statements, rows),
        (1, 0),
        "a writer retains the committed prefix"
    );
    append_placement_history(
        &mut writer,
        &team,
        "snapshot-move",
        [RunTransition::MemberRebound {
            member: placement.seat.member.clone(),
            previous_placement: placement.event_id.clone(),
            coordinator_placement: placement.event_id.clone(),
            destination: moved.clone(),
            binding_revision: "revision-next".into(),
            administrator_recovery: false,
        }],
    )
    .await;
    writer.finish(Ok(())).await.unwrap();

    let (rejected, _, tail_rows) =
        counted_rows(storage.with_member_read_history(&team, scope, inspect)).await;
    assert_eq!(rejected.unwrap_err(), LedgerError::SeatBindingChanged);
    assert_eq!(tail_rows, 1);
    let stale = prepare(&binding, MemberEntryAccess::SharedReadSnapshot).await;
    assert_eq!(
        stale,
        prepare(&binding, MemberEntryAccess::ReadSnapshot).await
    );
    assert!(stale.unwrap().0.is_empty());
    let after_move = storage.read_run_events(&team).await.unwrap();
    let updated = MemberPlacement {
        event_id: "snapshot-move-0".into(),
        ..placement.clone()
    };
    let moved_scope = MemberReadScope {
        placement: &updated,
        binding: &moved,
        ..scope
    };
    let visible = storage
        .with_member_read_history(&team, moved_scope, inspect)
        .await
        .unwrap();
    assert_eq!(visible, (false, after_move.clone()));
    let (warm_after_append, _, rows) =
        counted_rows(storage.with_member_read_history(&team, moved_scope, inspect)).await;
    assert_eq!(warm_after_append.unwrap(), (false, after_move));
    assert_eq!(
        rows, 0,
        "a committed suffix is shared with subsequent readers"
    );

    let mut writer = storage.begin_ledger_write().await.unwrap();
    append_placement_history(&mut writer, &team, "snapshot-end", [RunTransition::End]).await;
    assert!(
        writer
            .0
            .current_writer_history(&team)
            .await
            .unwrap()
            .projection()
            .unwrap()
            .is_ended()
    );
    writer.finish(Ok(())).await.unwrap();
    for bound in [None, Some(through)] {
        let (old, _, old_rows) = counted_rows(storage.writer_histories.read_snapshot(
            &mut older.0,
            &team,
            bound,
            |run, rows| Ok(inspect(run, rows)),
        ))
        .await;
        assert_eq!(old.unwrap(), (false, before.clone()));
        assert_eq!(old_rows, 2, "the cache is newer than this snapshot");
    }
    older.finish(Ok(())).await.unwrap();

    let (closed, _, rows) =
        counted_rows(storage.with_member_read_history(&team, moved_scope, inspect)).await;
    assert_eq!(closed.unwrap_err(), LedgerError::SeatBindingChanged);
    assert_eq!(
        rows, 0,
        "the older snapshot did not replace the committed cache"
    );
    let ended = prepare(&moved, MemberEntryAccess::SharedReadSnapshot).await;
    assert_eq!(
        ended,
        prepare(&moved, MemberEntryAccess::ReadSnapshot).await
    );
    let ended = ended.unwrap().0;
    assert_eq!(ended.len(), 1);
    assert!(ended[0].ended);
    assert_eq!(ended[0].event_id, "snapshot-move-0");
    let full_history = storage.read_run_events(&team).await.unwrap();
    let (closed_run, _, rows) = counted_rows(storage.with_run_history(&team, inspect)).await;
    assert_eq!(closed_run.unwrap(), Some((true, full_history.clone())));
    assert_eq!(rows, 0);
    storage.writer_histories.forget_fixture_prefixes();
    let (cold_closed, _, rows) = counted_rows(storage.with_run_history(&team, inspect)).await;
    let full_len = full_history.len();
    assert_eq!(cold_closed.unwrap(), Some((true, full_history)));
    assert_eq!(rows, full_len);
    let directory = storage
        .read_member_directory_snapshot(&moved, (origin, digest), |placements| {
            assert!(placements.is_empty());
            Ok(())
        })
        .await
        .unwrap();
    assert!(directory.iter().all(|run| run.id() != &team));

    let invalid = RunId("snapshot-invalid".into());
    seed(storage, &invalid.0, &moved, false).await;
    let original = read_discovery_payload(storage, "snapshot-invalid-0").await;
    replace_discovery_payload(storage, "snapshot-invalid-0", "{").await;
    assert_eq!(
        storage.read_run_events(&invalid).await.unwrap_err(),
        LedgerError::InvalidEvent
    );
    assert_eq!(
        storage
            .with_run_history(&invalid, inspect)
            .await
            .unwrap_err(),
        LedgerError::InvalidEvent
    );
    replace_discovery_payload(storage, "snapshot-invalid-0", &original).await;
}

pub(super) async fn seed(storage: &Storage, id: &str, binding: &SeatBinding, ended: bool) {
    seed_owned(storage, id, "operator", binding, ended).await;
}

async fn seed_owned(storage: &Storage, id: &str, owner: &str, binding: &SeatBinding, ended: bool) {
    seed_placement(storage, id, owner, None, binding, ended).await;
}

async fn seed_placement(
    storage: &Storage,
    id: &str,
    owner: &str,
    name: Option<azami_formation::TeamName>,
    binding: &SeatBinding,
    ended: bool,
) {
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
            name,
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
async fn sqlite_window_session_checks_for_candidates_before_the_writer() {
    let database = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    window_session_candidates(database.url()).await;
    database.close().unwrap();
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_window_session_checks_for_candidates_before_the_writer() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    window_session_candidates(database.url()).await;
}

async fn window_session_candidates(url: &str) {
    use crate::writer_diagnostics::TEST_WRITER_ACQUIRING;
    use std::sync::Arc;
    use tokio::sync::Notify;

    let storage = Storage::connect(url).await.unwrap();
    storage
        .migrate(crate::MigrationMode::Explicit)
        .await
        .unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap();
    let origin = "https://window-session.example.test";
    let digest = [43; 32];
    crate::test_fixtures::seed_enrolled_worker(&storage, "node", origin, &digest)
        .await
        .unwrap();
    let seat = SeatBinding {
        node_id: "node".into(),
        pane_id: "pane".into(),
        window_id: Some("window".into()),
        session_id: String::new(),
    };
    let member = MemberId("lead".into());
    let initial = || {
        [
            RunTransition::StartWithSeating {
                name: None,
                start: Box::new(v1::fixture_start()),
                operator_id: "operator".into(),
                communication_tag: None,
                source_run: None,
                seats: 1,
            },
            RunTransition::ChangeSeat(SeatingChange::Add {
                role: RoleId("lead".into()),
                member: member.clone(),
                binding: seat.clone(),
            }),
        ]
    };
    let attach = || {
        storage.attach_window_session(
            &seat,
            "observed",
            (origin, &digest),
            std::future::ready(Some(())),
            |_| None::<(String, bool, ())>,
        )
    };

    // With no committed candidate, the observation completes while another
    // transaction is preparing the first pending seat.
    let first = RunId("first-window-session".into());
    let mut writer = storage.begin_ledger_write().await.unwrap();
    append_placement_history(&mut writer, &first, &first.0, initial()).await;
    let acquiring = Arc::new(Notify::new());
    tokio::select! {
        result = TEST_WRITER_ACQUIRING.scope(Arc::clone(&acquiring), attach()) => {
            assert!(result.unwrap().is_empty());
        }
        () = acquiring.notified() => panic!("an empty candidate read tried to acquire the writer"),
    }
    writer.finish(Ok(())).await.unwrap();

    // The next observation sees the first placement. Move it away and seat a
    // different Member in its former window before the attachment obtains the writer.
    let successor = MemberId("successor".into());
    let mut writer = storage.begin_ledger_write().await.unwrap();
    append_placement_history(
        &mut writer,
        &first,
        "transfer-window-session",
        [
            RunTransition::SeatingPlanApplied { entries: 1 },
            RunTransition::ChangeSeat(SeatingChange::Transfer {
                role: RoleId("lead".into()),
                outgoing: member,
                successor: MemberId("other-lead".into()),
                binding: SeatBinding {
                    pane_id: "other-pane".into(),
                    window_id: Some("other-window".into()),
                    ..seat.clone()
                },
                tasks: Vec::new(),
            }),
        ],
    )
    .await;
    append_placement_history(
        &mut writer,
        &first,
        "replace-window-session",
        [
            RunTransition::SeatingPlanApplied { entries: 1 },
            RunTransition::ChangeSeat(SeatingChange::Add {
                role: RoleId("worker".into()),
                member: successor.clone(),
                binding: seat.clone(),
            }),
        ],
    )
    .await;
    let pending = TEST_WRITER_ACQUIRING.scope(Arc::clone(&acquiring), attach());
    tokio::pin!(pending);
    tokio::select! {
        result = &mut pending => panic!("attachment did not wait for the writer: {result:?}"),
        () = acquiring.notified() => {}
    }
    writer.finish(Ok(())).await.unwrap();
    assert!(pending.await.unwrap().is_empty(), "the seat has no Task");
    let events = storage.read_run_events(&first).await.unwrap();
    assert!(matches!(
        &events.last().unwrap().entry.event.transition,
        RunTransition::MemberSessionAttached { member: attached, session_id, .. }
            if attached == &successor && session_id == "observed"
    ));
    crate::test_fixtures::close_pool(&storage).await;
}

#[tokio::test]
async fn sqlite_team_directory_preserves_owner_node_and_lifecycle_scope() {
    let sqlite_fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    team_directory_contract(Storage::connect(sqlite_fixture.url()).await.unwrap()).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_team_directory_preserves_owner_node_and_lifecycle_scope() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    let url = database.url().to_owned();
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
    team_directory_contract(Storage::from_pool(Pool::Postgres(fixture))).await;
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
        ("a", "alice", "node-a", false),
        ("b", "bob", "node-a", false),
        ("c", "alice", "node-b", false),
        ("d", "alice", "node-b", true),
    ] {
        seed_owned(
            &storage,
            id,
            owner,
            &SeatBinding {
                window_id: None,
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
    // Keep every active owner's facts for application authorization.
    // An ended anchor is absent and cannot grant authority.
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
            ("a", "alice", "node-a", false),
            ("b", "bob", "node-a", false),
            ("c", "alice", "node-b", false),
        ]
    );
    for (index, run) in snapshot.iter().enumerate() {
        assert_eq!(
            storage.read_run_events(run.id()).await.unwrap(),
            before[index]
        );
    }

    let origin = "https://directory.example.test";
    let digest = [72; 32];
    let binding = SeatBinding {
        window_id: None,
        node_id: "node-a".into(),
        pane_id: "a".into(),
        session_id: "a".into(),
    };
    register_directory_worker(&storage, "node-a", origin, &digest).await;
    let directory = || {
        storage.read_member_directory_snapshot(&binding, (origin, &digest), |placements| {
            assert_eq!(placements.len(), 1);
            assert_eq!(placements[0].seat.run.0, "a");
            assert_eq!(placements[0].event_id, "a-1");
            Ok(())
        })
    };
    replace_discovery_payload(&storage, "d-0", "{").await;
    assert!(storage.read_run_events(&RunId("d".into())).await.is_err());
    let (actual, history_statements) = counted(directory()).await;
    assert_eq!(history_statements, 3, "one cold read per active Team");
    let (warm, statements, rows) = counted_rows(directory()).await;
    assert_eq!((statements, rows), (0, 0));
    assert_eq!(
        warm.unwrap()
            .iter()
            .map(Run::id)
            .cloned()
            .collect::<Vec<_>>(),
        snapshot.iter().map(Run::id).cloned().collect::<Vec<_>>()
    );
    assert_eq!(
        actual.unwrap().iter().map(Run::id).collect::<Vec<_>>(),
        snapshot.iter().map(Run::id).collect::<Vec<_>>()
    );
    assert_eq!(
        storage.read_team_directory_snapshot().await.unwrap().len(),
        3
    );

    worker_enrollment_team_counts(&storage, &binding, origin).await;

    replace_discovery_payload(&storage, "a-0", "{").await;
    // A fresh Storage must reject corrupt persisted history before it can cache it.
    let reopened = Storage::from_pool(match &storage.pool {
        Pool::Sqlite(pool) => Pool::Sqlite(pool.clone()),
        Pool::Postgres(pool) => Pool::Postgres(pool.clone()),
    });
    assert_eq!(
        reopened
            .read_member_directory_snapshot(&binding, (origin, &digest), |_| Ok(()))
            .await
            .unwrap_err(),
        LedgerError::InvalidEvent
    );
}

async fn worker_enrollment_team_counts(storage: &Storage, binding: &SeatBinding, origin: &str) {
    let team = RunId("b".into());
    let coordinator = MemberId("member".into());
    let reviewer = MemberId("reviewer".into());
    let role = RoleId("worker".into());
    let append = |command: &'static str, transition| {
        let team = &team;
        async move {
            let mut writer = storage.begin_ledger_write().await.unwrap();
            let mut events = Vec::new();
            if matches!(transition, RunTransition::ChangeSeat(_)) {
                events.push(RunTransition::SeatingPlanApplied { entries: 1 });
            }
            events.push(transition);
            append_placement_history(&mut writer, team, command, events).await;
            writer.finish(Ok(())).await.unwrap();
        }
    };
    let counts = |node| async move {
        let (actual, rows) =
            directory_trial::counted_streamed_rows(storage.worker_enrollment_teams(node)).await;
        assert_eq!(
            rows, 0,
            "enrollment count must not stream any Ledger Events"
        );
        let actual = actual.unwrap();
        let expected: Vec<_> = storage
            .read_team_directory_snapshot()
            .await
            .unwrap()
            .iter()
            .filter(|run| !run.is_ended())
            .filter_map(|run| {
                let seats = run
                    .effective_roles()
                    .filter(|role| {
                        run.occupant(&role.id)
                            .and_then(|member| run.seat_binding(member))
                            .is_some_and(|binding| binding.node_id == node)
                    })
                    .count();
                (seats > 0).then(|| (run.id().0.clone(), u64::try_from(seats).unwrap()))
            })
            .collect();
        assert_eq!(actual, expected);
        actual
    };
    assert_eq!(counts("node-a").await, [("a".into(), 1), ("b".into(), 1)]);
    append(
        "enrollment-extra",
        RunTransition::ChangeSeat(SeatingChange::Add {
            role: role.clone(),
            member: reviewer.clone(),
            binding: SeatBinding {
                pane_id: "second-window".into(),
                ..binding.clone()
            },
        }),
    )
    .await;
    assert_eq!(counts("node-a").await, [("a".into(), 1), ("b".into(), 2)]);

    let (_, before) =
        directory_trial::counted_streamed_rows(storage.read_team_directory_snapshot()).await;
    let mut writer = storage.begin_ledger_write().await.unwrap();
    append_placement_history(
        &mut writer,
        &team,
        "enrollment-history",
        std::iter::repeat_n(
            RunTransition::RecordMessage {
                by: coordinator.clone(),
            },
            128,
        ),
    )
    .await;
    writer.finish(Ok(())).await.unwrap();
    let (_, after) =
        directory_trial::counted_streamed_rows(storage.read_team_directory_snapshot()).await;
    assert_eq!(after, before + 128);
    assert_eq!(counts("node-a").await, [("a".into(), 1), ("b".into(), 2)]);

    append(
        "enrollment-vacate",
        RunTransition::ChangeSeat(SeatingChange::Vacate {
            role,
            member: reviewer,
        }),
    )
    .await;
    assert_eq!(counts("node-a").await, [("a".into(), 1), ("b".into(), 1)]);
    append(
        "enrollment-move",
        RunTransition::MemberRebound {
            member: coordinator,
            previous_placement: "b-1".into(),
            coordinator_placement: "b-1".into(),
            destination: SeatBinding {
                pane_id: "moved-window".into(),
                ..binding.clone()
            },
            binding_revision: "enrollment-moved".into(),
            administrator_recovery: false,
        },
    )
    .await;
    assert_eq!(counts("node-a").await, [("a".into(), 1), ("b".into(), 1)]);
    assert_eq!(counts("node-b").await, [("c".into(), 1)]);
    let inventory = storage.node_inventory(origin, "").await.unwrap();
    let [node] = inventory.entries.as_slice() else {
        panic!("expected the registered fixture Node");
    };
    let [first, rebound] = node.coordinator_teams.as_slice() else {
        panic!("expected both active coordinator seats");
    };
    assert_eq!((&*first.run_id, &*rebound.run_id), ("a", "b"));
    assert!(rebound.team_name.is_none());
    assert_eq!(rebound.member_id, "member");

    append("enrollment-end", RunTransition::End).await;
    register_directory_worker(storage, "node-b", origin, &[78; 32]).await;
    let authority = [79; 32];
    storage
        .configure_enrollment_registry(Some(&authority), Some(&[80; 32]), false)
        .await
        .unwrap();
    let remaining = storage
        .revoke_worker_as_bootstrap("node-b", origin, &authority)
        .await
        .unwrap()
        .unwrap();
    let [remaining] = remaining.as_slice() else {
        panic!("revocation must exclude the ended Team");
    };
    assert_eq!(
        (
            remaining.team_name.as_deref(),
            remaining.run_id.as_str(),
            remaining.member_id.as_str()
        ),
        (None, "c", "member")
    );
    assert_eq!(counts("node-a").await, [("a".into(), 1)]);
    assert!(counts("missing-node").await.is_empty());
}

async fn register_directory_worker(storage: &Storage, node: &str, origin: &str, digest: &[u8; 32]) {
    crate::test_fixtures::seed_enrolled_worker(storage, node, origin, digest)
        .await
        .unwrap();
}

// Count awaited history statements, without mixing in fixture setup or
// concurrent tests. The unchanged transaction and RPC exchanges are taken
// from the successful first-attempt path in the round-trip audit.
tokio::task_local! {
    static HISTORY_STATEMENTS: std::cell::Cell<usize>;
    static HISTORY_ROWS: std::cell::Cell<usize>;
    static PLACEMENT_EVENTS: std::cell::Cell<usize>;
}

pub(super) fn count_placement_event() {
    let _ = PLACEMENT_EVENTS.try_with(|count| count.set(count.get() + 1));
}

async fn counted_placements<T>(operation: impl Future<Output = T>) -> (T, usize) {
    PLACEMENT_EVENTS
        .scope(std::cell::Cell::new(0), async {
            (operation.await, PLACEMENT_EVENTS.with(std::cell::Cell::get))
        })
        .await
}

pub(super) fn count_history_rows(rows: usize) {
    let _ = HISTORY_ROWS.try_with(|count| count.set(count.get() + rows));
}

pub(super) async fn counted_rows<T>(operation: impl Future<Output = T>) -> (T, usize, usize) {
    HISTORY_ROWS
        .scope(std::cell::Cell::new(0), async {
            let (result, statements) = counted(operation).await;
            (result, statements, HISTORY_ROWS.with(std::cell::Cell::get))
        })
        .await
}

pub(super) fn count_history_statement() {
    let _ = HISTORY_STATEMENTS.try_with(|count| count.set(count.get() + 1));
}

pub(super) async fn counted<T>(operation: impl Future<Output = T>) -> (T, usize) {
    HISTORY_STATEMENTS
        .scope(std::cell::Cell::new(0), async {
            let result = operation.await;
            (result, HISTORY_STATEMENTS.with(std::cell::Cell::get))
        })
        .await
}

#[tokio::test]
async fn sqlite_enrolled_occupancy_loads_only_relevant_active_histories() {
    let sqlite_fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    enrolled_occupancy_contract(Storage::connect(sqlite_fixture.url()).await.unwrap()).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_enrolled_occupancy_loads_only_relevant_active_histories() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    let url = database.url().to_owned();
    let control = Storage::connect(&url).await.unwrap();
    let Pool::Postgres(pool) = &control.pool else {
        unreachable!()
    };
    sqlx::query("CREATE SCHEMA azami_enrolled_occupancy")
        .execute(pool)
        .await
        .unwrap();
    let options = url
        .parse::<sqlx::postgres::PgConnectOptions>()
        .unwrap()
        .options([("search_path", "azami_enrolled_occupancy")]);
    #[expect(
        clippy::disallowed_methods,
        reason = "Storage test uses an isolated disposable schema."
    )]
    let isolated = sqlx::PgPool::connect_with(options).await.unwrap();
    enrolled_occupancy_contract(Storage::from_pool(Pool::Postgres(isolated))).await;
    sqlx::query("DROP SCHEMA azami_enrolled_occupancy CASCADE")
        .execute(pool)
        .await
        .unwrap();
}

async fn enrolled_occupancy_contract(storage: Storage) {
    use std::collections::HashSet;

    storage
        .migrate(crate::MigrationMode::Explicit)
        .await
        .unwrap();
    let binding = |node: &str, pane: &str| SeatBinding {
        window_id: None,
        node_id: node.into(),
        pane_id: pane.into(),
        session_id: "old-session".into(),
    };
    for (name, node, pane, named) in [
        ("named-match", "node-a", "pane-a", true),
        ("unnamed-match", "node-b", "pane-b", false),
        ("other-pair", "node-a", "pane-b", true),
        ("other-pane", "node-b", "pane-c", false),
    ] {
        seed_placement(
            &storage,
            name,
            "operator",
            named.then(|| azami_formation::TeamName::parse(name).unwrap()),
            &binding(node, pane),
            false,
        )
        .await;
    }
    let targets = HashSet::from([
        ("node-a".into(), "pane-a".into()),
        ("node-b".into(), "pane-b".into()),
        ("node-c".into(), "pane-c".into()),
    ]);
    for closed in [0, 32] {
        for index in 0..closed {
            let name = format!("closed-{index}");
            seed_placement(
                &storage,
                &name,
                "operator",
                (index % 2 == 0).then(|| azami_formation::TeamName::parse(&name).unwrap()),
                &binding("node-c", "pane-c"),
                true,
            )
            .await;
        }
        let mut tx = storage.begin_ledger_read().await.unwrap();
        let mut before = (0, 0);
        let (result, prior_statements) = counted(visit_discovery_histories(
            tx.connection(),
            None,
            None,
            false,
            |history| {
                let events = history
                    .iter()
                    .map(|row| row.entry.event.clone())
                    .collect::<Vec<_>>();
                Run::replay(&events).unwrap();
                before.0 += 1;
                before.1 += history.len();
                Ok(())
            },
        ))
        .await;
        result.unwrap();
        let mut after = (0, 0);
        let (result, current_statements) = counted(enrolled_seats::visit_target_histories(
            tx.connection(),
            &targets,
            |history| {
                after.0 += 1;
                after.1 += history.len();
                Ok(())
            },
        ))
        .await;
        result.unwrap();
        let occupied = occupied_panes(tx.connection(), &targets).await.unwrap();
        tx.finish(Ok(())).await.unwrap();

        assert_eq!((prior_statements, current_statements), (1, 1));
        assert_eq!(before, (4 + closed, 8 + 3 * closed));
        assert_eq!(after, (2, 4));
        assert_eq!(
            occupied,
            HashSet::from([
                ("node-a".into(), "pane-a".into()),
                ("node-b".into(), "pane-b".into()),
            ])
        );
        eprintln!(
            "{} closed={closed}: queries {prior_statements}->{current_statements}; histories {}->{}; rows {}->{}",
            match &storage.pool {
                Pool::Sqlite(_) => "SQLite",
                Pool::Postgres(_) => "PostgreSQL",
            },
            before.0,
            after.0,
            before.1,
            after.1,
        );
    }
}

// This reproduces only the previous history-loading strategy. It reads the
// actual fixture and runs the same decoding and replay as live discovery.
async fn prior_discovery_seats(
    storage: &Storage,
    binding: &SeatBinding,
) -> Result<Vec<ActiveMemberSeat>, LedgerError> {
    let mut tx = storage.begin_ledger_write().await?;
    count_history_statement();
    const IDS: &str = "SELECT DISTINCT run_id FROM azami_ledger_events ORDER BY run_id";
    let ids: Vec<String> = match tx.connection() {
        LedgerConnection::Sqlite(conn) => sqlx::query_scalar(IDS).fetch_all(conn).await,
        LedgerConnection::Postgres(conn) => sqlx::query_scalar(IDS).fetch_all(conn).await,
    }
    .map_err(|_| LedgerError::Read)?;
    let mut seats = Vec::new();
    for id in ids {
        let mut history = read_run_events_through(tx.connection(), &RunId(id), i64::MAX).await?;
        collect_discovery_seats(&mut history, binding, &mut seats)?;
    }
    tx.finish(Ok(seats)).await
}

#[tokio::test]
async fn member_discovery_history_and_command_exchange_budgets_are_constant() {
    let sqlite_fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    discovery_exchange_contract(Storage::connect(sqlite_fixture.url()).await.unwrap()).await;
}

async fn discovery_exchange_contract(storage: Storage) {
    storage
        .migrate(crate::MigrationMode::Explicit)
        .await
        .unwrap();
    let origin = "https://discovery.example.test";
    let digest = [43; 32];
    crate::test_fixtures::seed_enrolled_worker(&storage, "node", origin, &digest)
        .await
        .unwrap();
    let binding = SeatBinding {
        window_id: None,
        node_id: "node".into(),
        pane_id: "pane".into(),
        session_id: "session".into(),
    };
    let other_binding = SeatBinding {
        window_id: None,
        pane_id: "other-pane".into(),
        ..binding.clone()
    };
    let discover = || storage.discover_member_seats(&binding, origin, &digest, || Ok(()));

    let (empty, count) = counted(discover()).await;
    assert!(empty.unwrap().is_empty());
    assert_eq!(count, 0);
    seed_placement(
        &storage,
        "selected",
        "operator",
        Some(azami_formation::TeamName::parse("selected").unwrap()),
        &binding,
        false,
    )
    .await;
    let mut actual = Vec::new();
    for teams in [1, 32] {
        if teams > 1 {
            for index in 1..teams {
                // Ended Teams had the matching binding, as they may in a real
                // Ledger. Live distractors must not introduce a second seat.
                let ended = index % 2 == 1;
                seed(
                    &storage,
                    &format!("distractor-{index:02}"),
                    if ended { &binding } else { &other_binding },
                    ended,
                )
                .await;
            }
        }
        let (old, old_history) = counted(prior_discovery_seats(&storage, &binding)).await;
        let ((new, new_history), placement_reads) = counted_placements(counted(discover())).await;
        let old = old.unwrap();
        assert_eq!(old.len(), 1);
        assert_eq!(old[0].run.0, "selected");
        assert_eq!(new.unwrap(), old);
        assert_eq!(old_history, 1 + teams);
        assert_eq!(
            new_history, 0,
            "seat discovery must not load Team histories"
        );
        assert_eq!(placement_reads, 1);
        actual.push((old_history, 1 + placement_reads));
    }

    // Fixed application SQL exchanges (BEGIN + statements + COMMIT),
    // excluding the discovery queries counted above. Discovery
    // contributes five fixed exchanges: two external Worker checks, BEGIN,
    // credential recheck and COMMIT. The current path selects seat rows
    // once and reads the named placement Event once for the occupied seat.
    // The remaining legacy command
    // exchanges follow the unchanged paths in the database round-trip audit.
    // The CLI applies its explicit Team selector to the same discovery result.
    for (command, fixed, expected) in [
        ("seat discovery", 5, [(7, 7), (38, 7)]),
        ("task create", 49, [(51, 51), (82, 51)]),
        ("task write", 44, [(46, 46), (77, 46)]),
        ("task read", 37, [(39, 39), (70, 39)]),
        ("task list", 34, [(36, 36), (67, 36)]),
        ("member show", 34, [(36, 36), (67, 36)]),
        ("team show (seated)", 34, [(36, 36), (67, 36)]),
    ] {
        let projected: Vec<_> = actual
            .iter()
            .map(|&(before, after)| (fixed + before, fixed + after))
            .collect();
        assert_eq!(projected, expected, "{command}");
        println!(
            "{command}: 1 Team {:?}, 32 Teams {:?}",
            projected[0], projected[1]
        );
    }
    current_seat_discovery_contract(&storage, &binding, (origin, &digest)).await;
}

async fn current_seat_discovery_contract(
    storage: &Storage,
    binding: &SeatBinding,
    (origin, digest): (&str, &[u8; 32]),
) {
    let team = RunId("selected".into());
    let lead = MemberId("member".into());
    let reviewer = MemberId("reviewer".into());
    let role = RoleId("worker".into());
    let reviewer_binding = SeatBinding {
        pane_id: "review-pane".into(),
        session_id: "review-session".into(),
        ..binding.clone()
    };
    let moved = SeatBinding {
        pane_id: "moved-pane".into(),
        session_id: "moved-session".into(),
        ..binding.clone()
    };
    let append = |command: &'static str, transitions: Vec<RunTransition>| {
        let team = &team;
        async move {
            let mut writer = storage.begin_ledger_write().await.unwrap();
            append_placement_history(&mut writer, team, command, transitions).await;
            writer.finish(Ok(())).await.unwrap();
        }
    };
    let compare = |binding: SeatBinding, expected_points| async move {
        let ((current, statements, rows), points) = counted_placements(counted_rows(
            storage.discover_member_seats(&binding, origin, digest, || Ok(())),
        ))
        .await;
        assert_eq!((statements, rows, points), (0, 0, expected_points));
        let mut reader = storage.begin_ledger_read().await.unwrap();
        let replayed = read_discovery_seats(reader.connection(), &binding).await;
        let replayed = reader.finish(replayed).await.unwrap();
        let current = current.unwrap();
        assert_eq!(current, replayed);
        current
    };
    assert_eq!(
        compare(binding.clone(), 1).await,
        [ActiveMemberSeat {
            run: team.clone(),
            team_name: Some(azami_formation::TeamName::parse("selected").unwrap()),
            member: lead.clone(),
            role: RoleId("lead".into()),
        }]
    );
    append(
        "discovery-history",
        vec![RunTransition::RecordMessage { by: lead.clone() }; 256],
    )
    .await;
    assert_eq!(compare(binding.clone(), 1).await.len(), 1);

    let original = read_discovery_payload(storage, "selected-1").await;
    replace_discovery_payload(storage, "selected-1", "{").await;
    assert_eq!(
        storage
            .discover_member_seats(binding, origin, digest, || Ok(()))
            .await,
        Err(LedgerError::InvalidEvent),
    );
    replace_discovery_payload(storage, "selected-1", &original).await;

    let original = read_discovery_payload(storage, "selected-0").await;
    replace_discovery_payload(storage, "selected-0", "{").await;
    assert_eq!(
        storage
            .discover_member_seats(binding, origin, digest, || Ok(()))
            .await
            .unwrap()
            .len(),
        1,
    );
    assert!(matches!(
        storage.read_member_placement_snapshot(&team, &lead).await,
        Err(LedgerError::InvalidEvent)
    ));
    replace_discovery_payload(storage, "selected-0", &original).await;

    assert!(compare(reviewer_binding.clone(), 0).await.is_empty());
    append(
        "discovery-seat",
        vec![
            RunTransition::SeatingPlanApplied { entries: 1 },
            RunTransition::ChangeSeat(SeatingChange::Add {
                member: reviewer.clone(),
                role: role.clone(),
                binding: reviewer_binding.clone(),
            }),
        ],
    )
    .await;
    assert_eq!(compare(reviewer_binding.clone(), 1).await[0].role, role);
    append(
        "discovery-vacate",
        vec![
            RunTransition::SeatingPlanApplied { entries: 1 },
            RunTransition::ChangeSeat(SeatingChange::Vacate {
                member: reviewer,
                role,
            }),
        ],
    )
    .await;
    assert!(compare(reviewer_binding, 0).await.is_empty());
    append(
        "discovery-rebind",
        vec![RunTransition::MemberRebound {
            member: lead,
            previous_placement: "selected-1".into(),
            coordinator_placement: "selected-1".into(),
            destination: moved.clone(),
            binding_revision: "moved-revision".into(),
            administrator_recovery: false,
        }],
    )
    .await;
    assert!(compare(binding.clone(), 0).await.is_empty());
    assert_eq!(
        compare(moved.clone(), 2).await[0].role,
        RoleId("lead".into())
    );
    append("discovery-end", vec![RunTransition::End]).await;
    assert!(compare(moved, 0).await.is_empty());
}

async fn member_entry_placement_contract(storage: &Storage, origin: &str, digest: &[u8; 32]) {
    use std::time::Duration;

    let run = RunId("placement-fixture".into());
    let worker = RoleId("worker".into());
    let extra = RoleId("extra".into());
    let member = MemberId("worker-member".into());
    let coordinator = MemberId("coordinator-member".into());
    let lead = RoleId("lead".into());
    let binding = SeatBinding {
        window_id: None,
        node_id: "node".into(),
        pane_id: "placement-pane".into(),
        session_id: "placement-session".into(),
    };
    let coordinator_binding = SeatBinding {
        window_id: None,
        pane_id: "coordinator-pane".into(),
        session_id: "coordinator-session".into(),
        ..binding.clone()
    };
    let mut start = v1::fixture_start();
    start
        .definition
        .roles
        .push(azami_formation::Role { id: extra.clone() });

    let initial = [
        RunTransition::StartWithSeating {
            name: None,
            start: Box::new(start),
            operator_id: "operator".into(),
            communication_tag: None,
            source_run: None,
            seats: 2,
        },
        RunTransition::ChangeSeat(SeatingChange::Add {
            role: lead,
            member: coordinator.clone(),
            binding: coordinator_binding.clone(),
        }),
        RunTransition::ChangeSeat(SeatingChange::Add {
            role: worker.clone(),
            member: member.clone(),
            binding: binding.clone(),
        }),
    ];
    let mut transaction = storage.begin_ledger_write().await.unwrap();
    append_placement_history(&mut transaction, &run, "placement-start", initial).await;
    transaction.finish(Ok(())).await.unwrap();

    let query = MemberEntryQuery {
        binding: &binding,
        team_name: None,
        authorize: None,
        team: Some(&run),
        allow_ended_coordinator: false,
        infer_task: false,
    };
    let read = || storage.with_member_entry(query, (origin, digest), Ok);
    let first = read().await.unwrap();
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].event_id, "placement-start-2");

    let mut transaction = storage.begin_ledger_write().await.unwrap();
    append_placement_history(
        &mut transaction,
        &run,
        "unrelated-task",
        [RunTransition::IssueTask {
            by: coordinator.clone(),
            task: Task {
                id: TaskId("unrelated-task".into()),
                member: coordinator,
                summary: "Unrelated report task".into(),
                touching: vec![],
                acceptance: vec!["Record a result".into()],
            },
        }],
    )
    .await;
    transaction.finish(Ok(())).await.unwrap();
    assert_eq!(read().await.unwrap(), first);

    let moves = |source, destination| {
        [
            RunTransition::SeatingPlanApplied { entries: 1 },
            RunTransition::ChangeSeat(SeatingChange::Reseat {
                source,
                destination,
                member: member.clone(),
                binding: binding.clone(),
            }),
        ]
    };
    let mut transaction = storage.begin_ledger_write().await.unwrap();
    append_placement_history(
        &mut transaction,
        &run,
        "placement-away",
        moves(worker.clone(), extra.clone()),
    )
    .await;
    append_placement_history(
        &mut transaction,
        &run,
        "placement-return",
        moves(extra, worker),
    )
    .await;

    use crate::writer_diagnostics::TEST_WRITER_ACQUIRING;
    let acquiring = std::sync::Arc::new(tokio::sync::Notify::new());
    let waiting = TEST_WRITER_ACQUIRING.scope(std::sync::Arc::clone(&acquiring), read());
    tokio::pin!(waiting);
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    tokio::select! {
        biased;
        result = &mut waiting => panic!("placement read returned before the writer completed: {result:?}"),
        started = tokio::time::timeout_at(deadline, acquiring.notified()) => {
            started.expect("placement read must reach the writer fence");
        }
    }
    transaction.finish(Ok(())).await.unwrap();
    let returned = tokio::time::timeout_at(deadline, waiting)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(returned.len(), 1);
    assert_eq!(returned[0].seat, first[0].seat);
    assert_eq!(returned[0].event_id, "placement-return-1");
    for access in [
        MemberEntryAccess::ReadSnapshot,
        MemberEntryAccess::WriterFence,
    ] {
        let old = MemberReadScope {
            placement: &first[0],
            binding: &binding,
            credential: (origin, digest),
            proof_access: Some(access),
            confirm_live: &|| panic!("returned seat must fail before old proof consumption"),
        };
        assert!(matches!(
            storage.read_member_entry_history(&run, old).await,
            Err(LedgerError::FormationPreparationRejected)
        ));
        assert!(
            storage
                .read_member_entry_history(
                    &run,
                    MemberReadScope {
                        placement: &returned[0],
                        confirm_live: &|| Ok(()),
                        ..old
                    }
                )
                .await
                .is_ok()
        );
    }

    let replacement = SeatBinding {
        window_id: None,
        pane_id: "replacement-pane".into(),
        session_id: "replacement-session".into(),
        ..binding.clone()
    };
    let added = SeatBinding {
        window_id: None,
        pane_id: "added-pane".into(),
        session_id: "added-session".into(),
        ..binding.clone()
    };
    let replacement_member = MemberId("replacement-member".into());
    let role = RoleId("additive-role".into());
    let worker = first[0].seat.role.clone();
    let mut transaction = storage.begin_ledger_write().await.unwrap();
    append_placement_history(
        &mut transaction,
        &run,
        "placement-transfer",
        [
            RunTransition::SeatingPlanApplied { entries: 1 },
            RunTransition::ChangeSeat(SeatingChange::Transfer {
                role: worker,
                outgoing: member,
                successor: replacement_member.clone(),
                binding: replacement.clone(),
                tasks: vec![],
            }),
        ],
    )
    .await;
    append_placement_history(
        &mut transaction,
        &run,
        "placement-additive",
        [
            RunTransition::RolesAdded {
                roles: vec![role.clone()],
                intent_digest: [8; 32],
                actor_binding: None,
            },
            RunTransition::SeatingPlanApplied { entries: 1 },
            RunTransition::ChangeSeat(SeatingChange::Add {
                role: role.clone(),
                member: MemberId("added-member".into()),
                binding: added.clone(),
            }),
        ],
    )
    .await;
    transaction.finish(Ok(())).await.unwrap();
    assert!(read().await.unwrap().is_empty());
    for target in [&binding, &replacement, &added] {
        let previous = discovery_sample(storage, target, false).await.0;
        let current = discovery_sample(storage, target, true).await.0;
        assert_eq!(current, previous);
    }
    for (binding, event_id) in [
        (&replacement, "placement-transfer-1"),
        (&added, "placement-additive-2"),
    ] {
        let matches = storage
            .with_member_entry(MemberEntryQuery { binding, ..query }, (origin, digest), Ok)
            .await
            .unwrap();
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].event_id, event_id);
    }
    let mut transaction = storage.begin_ledger_write().await.unwrap();
    append_placement_history(
        &mut transaction,
        &run,
        "placement-vacate",
        [
            RunTransition::SeatingPlanApplied { entries: 1 },
            RunTransition::ChangeSeat(SeatingChange::Vacate {
                role,
                member: MemberId("added-member".into()),
            }),
        ],
    )
    .await;
    transaction.finish(Ok(())).await.unwrap();
    assert!(
        storage
            .with_member_entry(
                MemberEntryQuery {
                    binding: &added,
                    ..query
                },
                (origin, digest),
                Ok
            )
            .await
            .unwrap()
            .is_empty()
    );

    let _reader = storage.register_ledger_reader().await.unwrap();
    let coordinator_query = MemberEntryQuery {
        binding: &coordinator_binding,
        ..query
    };
    let coordinator_seats = storage
        .with_member_entry(coordinator_query, (origin, digest), Ok)
        .await
        .unwrap();
    let [coordinator_placement] = coordinator_seats.as_slice() else {
        panic!("expected one coordinator placement");
    };
    let rebound = SeatBinding {
        pane_id: "rebound-pane".into(),
        session_id: "rebound-session".into(),
        ..replacement.clone()
    };
    storage
        .rebind_member(
            crate::MemberRebind {
                run: &run,
                member: &replacement_member,
                previous_placement: "placement-transfer-1",
                destination: &rebound,
                binding_revision: "rebound-revision",
                command_id: "placement-rebind",
                occurred_at: 2,
            },
            crate::RebindAuthority::Coordinator {
                placement: coordinator_placement,
                admission: Some(MemberWriteAdmission {
                    query: coordinator_query,
                    credential: (origin, digest),
                    consume: &|placements| {
                        placements
                            .contains(coordinator_placement)
                            .then_some(())
                            .ok_or(LedgerError::SeatBindingChanged)
                    },
                    confirm_live: &|| Ok(()),
                    commit_gate: None,
                    record_outcome: &|_| {},
                }),
            },
            async |_| Ok(((), Ok(()))),
        )
        .await
        .unwrap();

    for (binding, expected) in [
        (&replacement, None),
        (&rebound, Some("member-rebind:placement-rebind")),
    ] {
        let previous = generated_seat_view(storage, binding, false, false).await;
        let current = storage
            .with_member_entry(
                MemberEntryQuery {
                    binding,
                    team: None,
                    ..query
                },
                (origin, digest),
                Ok,
            )
            .await
            .unwrap();
        assert_eq!(current, previous);
        assert_eq!(current.len(), usize::from(expected.is_some()));
        assert_eq!(current.first().map(|seat| seat.event_id.as_str()), expected);
    }
}

async fn append_placement_history(
    transaction: &mut LedgerWriteTx,
    run: &RunId,
    command: &str,
    transitions: impl IntoIterator<Item = RunTransition>,
) {
    let actor = SeatingActor::Operator {
        operator_id: "operator".into(),
    };
    for (index, transition) in transitions.into_iter().enumerate() {
        let provenance = requires_lifecycle_actor(&transition).then_some(&actor);
        append(
            transaction.connection(),
            &NewLedgerEvent {
                event_id: format!("{command}-{index}"),
                occurred_at: 1,
                source_at: None,
                actor: LedgerActor::default(),
                node_id: None,
                command_id: Some(command.into()),
                causation_id: None,
                event: RunEvent {
                    run: run.clone(),
                    transition,
                },
            },
            provenance,
            None,
            None,
        )
        .await
        .unwrap();
    }
}

async fn discovery_sample(
    storage: &Storage,
    binding: &SeatBinding,
    scoped: bool,
) -> (Result<Vec<ActiveMemberSeat>, LedgerError>, usize, u128) {
    let mut transaction = storage.begin_ledger_read().await.unwrap();
    let mut seats = Vec::new();
    let mut rows = 0;
    let visit = |history: &mut Vec<LedgerEvent>| {
        rows += history.len();
        collect_discovery_seats(history, binding, &mut seats)
    };
    let started = std::time::Instant::now();
    let result = if scoped {
        enrolled_seats::visit_binding_histories(transaction.connection(), binding, false, visit)
            .await
    } else {
        visit_discovery_histories(transaction.connection(), None, None, false, visit).await
    };
    let micros = started.elapsed().as_micros();
    let result = transaction.finish(result.map(|()| seats)).await;
    (result, rows, micros)
}

async fn discovery_integrity_contract(storage: &Storage, binding: &SeatBinding) {
    // The old and new paths agree before a selected Team contains bad data.
    let before = discovery_sample(storage, binding, false).await.0;
    let after = discovery_sample(storage, binding, true).await.0;
    assert_eq!(before, after);
    assert!(before.is_ok());

    let event_id = "first-1";
    let original = read_discovery_payload(storage, event_id).await;
    replace_discovery_payload(storage, event_id, "{").await;
    for scoped in [false, true] {
        assert_eq!(
            discovery_sample(storage, binding, scoped).await.0,
            Err(LedgerError::InvalidEvent)
        );
    }
    replace_discovery_payload(storage, event_id, &original).await;

    // The targeted route no longer incidentally validates unrelated Teams.
    // Explicit history reads still surface their corrupt events.
    let event_id = "other-0";
    let original = read_discovery_payload(storage, event_id).await;
    let before = discovery_sample(storage, binding, true).await.0.unwrap();
    replace_discovery_payload(storage, event_id, "{").await;
    assert_eq!(
        discovery_sample(storage, binding, false).await.0,
        Err(LedgerError::InvalidEvent)
    );
    assert_eq!(
        discovery_sample(storage, binding, true).await.0.unwrap(),
        before
    );
    assert_eq!(
        storage.read_run_events(&RunId("other".into())).await,
        Err(LedgerError::InvalidEvent)
    );

    replace_discovery_payload(storage, event_id, &original).await;
}

async fn read_discovery_payload(storage: &Storage, id: &str) -> String {
    let mut tx = storage.begin_ledger_read().await.unwrap();
    const SQL: &str = "SELECT transition FROM azami_ledger_events WHERE event_id = $1";
    let payload = match tx.connection() {
        LedgerConnection::Sqlite(conn) => sqlx::query_scalar(SQL).bind(id).fetch_one(conn).await,
        LedgerConnection::Postgres(conn) => sqlx::query_scalar(SQL).bind(id).fetch_one(conn).await,
    }
    .unwrap();
    tx.finish(Ok(payload)).await.unwrap()
}

async fn replace_discovery_payload(storage: &Storage, id: &str, payload: &str) {
    let mut tx = storage.begin_ledger_write().await.unwrap();
    const SQL: &str = "UPDATE azami_ledger_events SET transition = $1 WHERE event_id = $2";
    match tx.connection() {
        LedgerConnection::Sqlite(conn) => sqlx::query(SQL)
            .bind(payload)
            .bind(id)
            .execute(conn)
            .await
            .map(|_| ()),
        LedgerConnection::Postgres(conn) => sqlx::query(SQL)
            .bind(payload)
            .bind(id)
            .execute(conn)
            .await
            .map(|_| ()),
    }
    .unwrap();
    tx.finish(Ok(())).await.unwrap();
}

#[tokio::test]
#[ignore = "performance trial uses a synthetic 70,000-Event Ledger"]
async fn sqlite_discovery_rows_trial() {
    let directory = tempfile::tempdir().unwrap();
    let url = format!(
        "sqlite://{}?mode=rwc",
        directory.path().join("discovery.sqlite").display()
    );
    discovery_rows_trial(Storage::connect(&url).await.unwrap(), "sqlite").await;
}

#[tokio::test]
#[ignore = "performance trial requires a fresh disposable PostgreSQL database"]
async fn postgres_discovery_rows_trial() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    let url = database.url().to_owned();
    discovery_rows_trial(Storage::connect(&url).await.unwrap(), "postgres").await;
}

async fn discovery_rows_trial(storage: Storage, backend: &str) {
    storage
        .migrate(crate::MigrationMode::Explicit)
        .await
        .unwrap();
    let binding = SeatBinding {
        window_id: None,
        node_id: "trial-node".into(),
        pane_id: "trial-pane".into(),
        session_id: "trial-session".into(),
    };
    let other = SeatBinding {
        window_id: None,
        pane_id: "trial-other-pane".into(),
        ..binding.clone()
    };
    for selected in ["selected-one", "selected-two"] {
        seed(&storage, selected, &binding, false).await;
    }
    for index in 0..22 {
        seed(&storage, &format!("active-trial-{index:02}"), &other, false).await;
    }
    for index in 0..64 {
        seed(&storage, &format!("ended-trial-{index:02}"), &other, false).await;
    }
    // Repeat a valid stateless Message transition before closing each Team.
    // The trial measures Event reads and replay, without Message-body IO.
    const FILL: &str = r#"
        WITH RECURSIVE ordinal(n) AS (
            VALUES (1) UNION ALL SELECT n + 1 FROM ordinal WHERE n < 1090
        )
        INSERT INTO azami_ledger_events (
            event_id, run_id, event_type, schema_version, occurred_at, transition
        )
        SELECT run_id || '-message-' || n, run_id, 'message_recorded', 1, 2,
               '{"message_recorded":{"by":"member"}}'
        FROM azami_ledger_events CROSS JOIN ordinal
        WHERE run_id LIKE 'ended-trial-%' AND event_id = run_id || '-0'
    "#;
    let mut tx = storage.begin_ledger_write().await.unwrap();
    let inserted = match tx.connection() {
        LedgerConnection::Sqlite(conn) => sqlx::query(FILL)
            .execute(conn)
            .await
            .unwrap()
            .rows_affected(),
        LedgerConnection::Postgres(conn) => sqlx::query(FILL)
            .execute(conn)
            .await
            .unwrap()
            .rows_affected(),
    };
    assert_eq!(inserted, 69_760);
    for index in 0..64 {
        let team = format!("ended-trial-{index:02}");
        append_placement_history(
            &mut tx,
            &RunId(team.clone()),
            &format!("{team}-end"),
            [RunTransition::End],
        )
        .await;
    }
    tx.finish(Ok(())).await.unwrap();

    let reference = discovery_sample(&storage, &binding, false).await.0.unwrap();
    assert_eq!(reference.len(), 2);
    assert_eq!(
        discovery_sample(&storage, &binding, true).await.0.unwrap(),
        reference
    );
    let sample = async |phase, pair, position, scoped| {
        let (actual, rows, micros) = discovery_sample(&storage, &binding, scoped).await;
        assert_eq!(actual.unwrap(), reference);
        assert_eq!(rows, if scoped { 4 } else { 70_000 });
        println!(
            "discovery_sample backend={backend} phase={phase} pair={pair} order={position} scoped={scoped} rows={rows} micros={micros}"
        );
    };
    for pair in 0..5 {
        sample("AA", pair, 0, false).await;
        sample("AA", pair, 1, false).await;
    }
    for pair in 0..10 {
        let first = pair % 2 == 1;
        sample("AB", pair, 0, first).await;
        sample("AB", pair, 1, !first).await;
    }
}

#[tokio::test]
async fn sqlite_generated_seat_histories_match_full_replay() {
    let sqlite_fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    let storage = Storage::connect(sqlite_fixture.url()).await.unwrap();
    generated_seat_histories(&storage).await;
}

#[tokio::test]
#[ignore = "requires an empty disposable PostgreSQL database"]
async fn postgres_generated_seat_histories_match_full_replay() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    let url = database.url().to_owned();
    let storage = Storage::connect(&url).await.unwrap();
    generated_seat_histories(&storage).await;
}

#[derive(Clone, Copy, Debug)]
enum GeneratedSeatChange {
    Initial,
    Reseat,
    SamePaneReconnect,
    Rebind,
    Continuation,
    Handover,
    End,
}

async fn generated_seat_histories(storage: &Storage) {
    use std::collections::HashSet;

    storage
        .migrate(crate::MigrationMode::Explicit)
        .await
        .unwrap();
    let origin = "https://generated-discovery.example.test";
    let mut bindings = HashSet::new();
    let mut active_bindings = Vec::new();
    let changes = [
        GeneratedSeatChange::Initial,
        GeneratedSeatChange::Reseat,
        GeneratedSeatChange::SamePaneReconnect,
        GeneratedSeatChange::Rebind,
        GeneratedSeatChange::Continuation,
        GeneratedSeatChange::Handover,
        GeneratedSeatChange::End,
    ];
    for group in 0..4_u8 {
        let node = format!("generated-node-{group}");
        let digest = [70 + group; 32];
        crate::test_fixtures::seed_enrolled_worker(storage, &node, origin, &digest)
            .await
            .unwrap();
        let target = SeatBinding {
            window_id: None,
            node_id: node,
            pane_id: "shared-pane".into(),
            session_id: "current-session".into(),
        };
        active_bindings.push((target.clone(), digest));
        bindings.insert(target.clone());
        for (index, change) in changes.into_iter().enumerate() {
            let team = RunId(format!("generated-{group}-{index}"));
            let source = match change {
                GeneratedSeatChange::Initial
                | GeneratedSeatChange::Reseat
                | GeneratedSeatChange::End => target.clone(),
                GeneratedSeatChange::SamePaneReconnect => SeatBinding {
                    session_id: format!("older-session-{index}"),
                    ..target.clone()
                },
                _ => SeatBinding {
                    pane_id: format!("previous-pane-{index}"),
                    session_id: format!("older-session-{index}"),
                    ..target.clone()
                },
            };
            bindings.insert(source.clone());
            append_generated_seat_history(storage, &team, &source, &target, change).await;
            let history = storage
                .read_run_events(&team)
                .await
                .unwrap_or_else(|error| panic!("read {} {change:?}: {error:?}", team.0));
            let events: Vec<_> = history.into_iter().map(|row| row.entry.event).collect();
            Run::replay(&events)
                .unwrap_or_else(|error| panic!("replay {} {change:?}: {error:?}", team.0));
        }
    }

    // Exercise an absent node and a pane/session pairing that never belonged
    // to the queried Worker, in addition to every source and destination.
    bindings.insert(SeatBinding {
        node_id: "generated-absent".into(),
        ..active_bindings[0].0.clone()
    });
    for binding in &bindings {
        for active_only in [false, true] {
            let expected = generated_seat_view(storage, binding, active_only, false).await;
            let actual = generated_seat_view(storage, binding, active_only, true).await;
            assert_eq!(actual, expected, "{binding:?}, active_only={active_only}");
        }
    }

    for (binding, digest) in active_bindings {
        let all = generated_seat_view(storage, &binding, false, false).await;
        assert_eq!(all.len(), changes.len());
        assert_eq!(all.iter().filter(|entry| entry.ended).count(), 1);
        let expected: Vec<_> = all.into_iter().filter(|entry| !entry.ended).collect();
        assert_eq!(expected.len(), 6);
        for access in [
            MemberEntryAccess::ReadSnapshot,
            MemberEntryAccess::WriterFence,
        ] {
            let placements = storage
                .with_member_entry_authority(
                    MemberEntryQuery {
                        binding: &binding,
                        team: None,
                        team_name: None,
                        authorize: None,
                        allow_ended_coordinator: false,
                        infer_task: false,
                    },
                    (origin, &digest),
                    access,
                    false,
                    |_, _| true,
                    |placements, _, _| Ok(placements),
                )
                .await
                .unwrap();
            assert_eq!(placements, expected, "{binding:?}");
        }
    }
}

async fn append_generated_seat_history(
    storage: &Storage,
    team: &RunId,
    source: &SeatBinding,
    target: &SeatBinding,
    change: GeneratedSeatChange,
) {
    let lead = RoleId("lead".into());
    let worker = RoleId("worker".into());
    let spare = RoleId("spare".into());
    let coordinator = MemberId("coordinator".into());
    let member = MemberId("member".into());
    let start = azami_formation::RunStart {
        definition: azami_formation::FormationDefinition {
            id: azami_formation::FormationId("generated-discovery".into()),
            coordinator: lead.clone(),
            roles: [&lead, &worker, &spare]
                .into_iter()
                .map(|id| azami_formation::Role { id: id.clone() })
                .collect(),
            task_defaults: azami_formation::TaskDefaults::default(),
        },
        definition_digest: "generated-fixture".into(),
        azami_version: "fixture".into(),
        policy_version: "1".into(),
        enrolled_create: None,
    };
    let mut tx = storage.begin_ledger_write().await.unwrap();
    append_placement_history(
        &mut tx,
        team,
        &team.0,
        [
            RunTransition::StartWithSeating {
                name: Some(azami_formation::TeamName::parse(&team.0).unwrap()),
                start: Box::new(start),
                operator_id: "operator".into(),
                communication_tag: None,
                source_run: None,
                seats: 2,
            },
            RunTransition::ChangeSeat(SeatingChange::Add {
                role: lead,
                member: coordinator.clone(),
                binding: SeatBinding {
                    pane_id: "coordinator-pane".into(),
                    session_id: "coordinator-session".into(),
                    ..source.clone()
                },
            }),
            RunTransition::ChangeSeat(SeatingChange::Add {
                role: worker.clone(),
                member: member.clone(),
                binding: source.clone(),
            }),
        ],
    )
    .await;
    let command = format!("{}-change", team.0);
    match change {
        GeneratedSeatChange::Initial => {}
        GeneratedSeatChange::End => {
            append_placement_history(&mut tx, team, &command, [RunTransition::End]).await;
        }
        GeneratedSeatChange::Reseat => {
            append_placement_history(
                &mut tx,
                team,
                &command,
                [
                    RunTransition::SeatingPlanApplied { entries: 1 },
                    RunTransition::ChangeSeat(SeatingChange::Reseat {
                        source: worker,
                        destination: spare,
                        member,
                        binding: target.clone(),
                    }),
                ],
            )
            .await;
        }
        GeneratedSeatChange::SamePaneReconnect
        | GeneratedSeatChange::Rebind
        | GeneratedSeatChange::Continuation => {
            let previous_placement = format!("{}-2", team.0);
            let actor = match change {
                GeneratedSeatChange::Rebind => SeatingActor::Operator {
                    operator_id: "operator".into(),
                },
                _ => SeatingActor::EnrolledWorker {
                    node_id: target.node_id.clone(),
                },
            };
            append(
                tx.connection(),
                &NewLedgerEvent {
                    event_id: format!("{command}-0"),
                    occurred_at: 2,
                    source_at: None,
                    actor: LedgerActor::default(),
                    node_id: Some(target.node_id.clone()),
                    command_id: Some(command),
                    causation_id: Some(previous_placement.clone()),
                    event: RunEvent {
                        run: team.clone(),
                        transition: RunTransition::MemberRebound {
                            member,
                            previous_placement,
                            coordinator_placement: format!("{}-1", team.0),
                            destination: target.clone(),
                            binding_revision: "generated-revision".into(),
                            administrator_recovery: false,
                        },
                    },
                },
                Some(&actor),
                None,
                None,
            )
            .await
            .unwrap();
        }
        GeneratedSeatChange::Handover => {
            let task = TaskId(format!("task:{}", team.0));
            let successor = MemberId("successor".into());
            append_placement_history(
                &mut tx,
                team,
                &format!("{}-task", team.0),
                [RunTransition::IssueTask {
                    by: coordinator,
                    task: Task {
                        id: task.clone(),
                        member: member.clone(),
                        summary: "Generated handover".into(),
                        touching: vec![],
                        acceptance: vec!["Preserve the assignee".into()],
                    },
                }],
            )
            .await;
            append_placement_history(
                &mut tx,
                team,
                &command,
                [
                    RunTransition::SeatingPlanApplied { entries: 2 },
                    RunTransition::ChangeSeat(SeatingChange::Transfer {
                        role: worker,
                        outgoing: member,
                        successor: successor.clone(),
                        binding: target.clone(),
                        tasks: vec![task.clone()],
                    }),
                    RunTransition::SeatingHandover {
                        task,
                        successor,
                        by: None,
                    },
                ],
            )
            .await;
        }
    }
    tx.finish(Ok(())).await.unwrap();
}

async fn generated_seat_view(
    storage: &Storage,
    binding: &SeatBinding,
    active_only: bool,
    scoped: bool,
) -> Vec<crate::MemberPlacement> {
    let mut tx = storage.begin_ledger_read().await.unwrap();
    let mut placements = Vec::new();
    let visit = |history: &mut Vec<LedgerEvent>| {
        let events: Vec<_> = history.iter().map(|row| row.entry.event.clone()).collect();
        let run = Run::replay(&events).map_err(|_| LedgerError::InvalidEvent)?;
        for role in run.effective_roles() {
            if let Some(member) = run.occupant(&role.id)
                && run.seat_binding(member) == Some(binding)
            {
                placements.push(crate::MemberPlacement {
                    seat: ActiveMemberSeat {
                        run: run.id().clone(),
                        team_name: run.name().cloned(),
                        member: member.clone(),
                        role: role.id.clone(),
                    },
                    event_id: member_entry::placement_event_id(history, member)
                        .ok_or(LedgerError::InvalidEvent)?
                        .to_owned(),
                    ended: run.is_ended(),
                    inferred_task: None,
                });
            }
        }
        Ok(())
    };
    let result = if scoped {
        visit_member_histories(tx.connection(), binding, None, None, active_only, visit).await
    } else {
        visit_discovery_histories(tx.connection(), None, None, active_only, visit).await
    };
    tx.finish(result.map(|()| placements)).await.unwrap()
}

#[tokio::test]
async fn sqlite_missing_team_checks_current_seat_without_history() {
    let database = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    missing_team_seat_presence(Storage::connect(database.url()).await.unwrap()).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_missing_team_checks_current_seat_without_history() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    missing_team_seat_presence(Storage::connect(database.url()).await.unwrap()).await;
}

async fn missing_team_seat_presence(storage: Storage) {
    storage
        .migrate(crate::MigrationMode::Explicit)
        .await
        .unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap();
    let origin = "https://discovery.example.test";
    let digest = [43; 32];
    register_directory_worker(&storage, "node", origin, &digest).await;
    let binding = SeatBinding {
        node_id: "node".into(),
        pane_id: "pane".into(),
        session_id: "session".into(),
        window_id: None,
    };
    let missing = azami_formation::TeamName::parse("missing-team").unwrap();
    let probe = |binding, digest| {
        storage.with_member_entry_authority(
            MemberEntryQuery {
                binding,
                team: None,
                team_name: Some(&missing),
                authorize: None,
                allow_ended_coordinator: true,
                infer_task: false,
            },
            (origin, digest),
            MemberEntryAccess::SharedReadSnapshot,
            true,
            |_, _| true,
            |placements, unseated, _| {
                assert!(placements.is_empty());
                Ok(unseated)
            },
        )
    };
    assert!(probe(&binding, &digest).await.unwrap());
    seed(&storage, "closed", &binding, true).await;
    assert!(probe(&binding, &digest).await.unwrap());
    seed(&storage, "current", &binding, false).await;

    let ((result, statements), rows) =
        directory_trial::counted_streamed_rows(counted(probe(&binding, &digest))).await;
    assert!(!result.unwrap());
    assert_eq!((statements, rows), (0, 0), "presence needs no history");

    let other = SeatBinding {
        session_id: "other-conversation".into(),
        ..binding.clone()
    };
    assert!(probe(&other, &digest).await.unwrap());
    let wrong_digest = [44; 32];
    assert_eq!(
        probe(&binding, &wrong_digest).await,
        Err(LedgerError::WorkerCredentialRejected)
    );

    let mut writer = storage.begin_ledger_write().await.unwrap();
    append_placement_history(
        &mut writer,
        &RunId("current".into()),
        "move-current-seat",
        [RunTransition::MemberRebound {
            member: MemberId("member".into()),
            previous_placement: "current-1".into(),
            coordinator_placement: "current-1".into(),
            destination: other.clone(),
            binding_revision: "next".into(),
            administrator_recovery: false,
        }],
    )
    .await;
    writer.finish(Ok(())).await.unwrap();
    assert!(probe(&binding, &digest).await.unwrap());
    assert!(!probe(&other, &digest).await.unwrap());

    let pending = SeatBinding {
        pane_id: "pending".into(),
        session_id: String::new(),
        window_id: Some("window".into()),
        ..binding.clone()
    };
    seed(&storage, "pending", &pending, false).await;
    assert!(!probe(&pending, &digest).await.unwrap());
    let different_window = SeatBinding {
        window_id: Some("another-window".into()),
        ..pending.clone()
    };
    assert!(probe(&different_window, &digest).await.unwrap());
}
