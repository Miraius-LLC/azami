use crate::{
    MemberEntryAccess, MemberEntryQuery, ObservedRebindSource, RecordedMemberCommand,
    StatusHistoryTarget,
};

use super::{
    delivery_scan_tests::{append_events, scan_binding, scan_storage},
    member_discovery_tests::{
        counted, counted_rows, directory_trial, replace_discovery_payload, seed, seed_placement,
    },
    *,
};

const ORIGIN: &str = "https://ledger.example";
const CREDENTIAL: [u8; 32] = [7; 32];

fn issue(id: &str) -> (String, RunTransition) {
    let member = MemberId("member".into());
    (
        id.into(),
        RunTransition::IssueTask {
            by: member.clone(),
            task: Task {
                id: TaskId(format!("task:{id}")),
                member,
                summary: "Continue after the window moves".into(),
                touching: vec![],
                acceptance: vec!["Report once".into()],
            },
        },
    )
}

async fn assert_history_is_current(storage: &Storage, team: &RunId, binding: &SeatBinding) {
    let events: Vec<_> = storage
        .read_run_events(team)
        .await
        .unwrap()
        .into_iter()
        .map(|row| row.entry.event)
        .collect();
    let expected = Run::replay(&events).unwrap();
    storage
        .with_run_history(team, |run, history| {
            assert_eq!(run, &expected);
            assert_eq!(history.iter().count(), events.len());
            let seat = run.seat_binding(&MemberId("member".into())).unwrap();
            assert_eq!(seat.session_id, binding.session_id);
        })
        .await
        .unwrap()
        .unwrap();
}

/// Reach a log statement before a test counts what it writes.
///
/// The first thread that reaches a statement decides whether it is enabled. A
/// thread of another test has no subscriber and would disable it. Adding the
/// counting subscriber afterwards enables every statement reached so far, but
/// tracing registers a statement only while some subscriber exists.
async fn with_log_statement_registered<T>(operation: impl Future<Output = T>) -> T {
    let _registering = tracing::subscriber::set_default(
        tracing_subscriber::fmt()
            .with_writer(std::io::sink)
            .finish(),
    );
    operation.await
}

#[tokio::test]
async fn sqlite_observed_rebind_reads_only_new_events() {
    let fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    observed_rebind_reads_only_new_events(fixture.url()).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_observed_rebind_reads_only_new_events() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    observed_rebind_reads_only_new_events(database.url()).await;
}

async fn observed_rebind_reads_only_new_events(url: &str) {
    let storage = scan_storage(url).await;
    let other = Storage::connect(url).await.unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap();
    crate::test_fixtures::seed_enrolled_worker(&storage, "node", ORIGIN, &CREDENTIAL)
        .await
        .unwrap();
    let binding = scan_binding("node", "pane");
    let team = RunId("moving".into());
    seed(&storage, &team.0, &binding, false).await;
    let messages = (0..200).map(|index| {
        let by = MemberId("member".into());
        (
            format!("message-{index}"),
            RunTransition::RecordMessage { by },
        )
    });
    append_events(&storage, &team.0, &binding, messages).await;
    storage
        .remember_direct_window("node", "pane", &binding.session_id, "window")
        .await
        .unwrap();
    let rebind = async |storage: &Storage, session: &str, confirm: bool| {
        let destination = SeatBinding {
            session_id: session.into(),
            ..binding.clone()
        };
        let source = ObservedRebindSource::Native {
            continues: Some(|_, _, _| true),
            moved: None,
            replaced: &[],
            current_windows: None,
            checked_snapshot: false,
        };
        storage
            .rebind_observed_window(
                &destination,
                (Some("window"), session, source),
                (ORIGIN, &CREDENTIAL),
                |_| async move { confirm.then_some(()) },
            )
            .await
    };
    storage.with_run_history(&team, |_, _| ()).await.unwrap();
    // Another Storage adds work after this one kept the history.
    append_events(&other, &team.0, &binding, [issue("late")]).await;

    let refused = rebind(&storage, "refused-session", false).await;
    assert!(matches!(refused, Err(LedgerError::TargetSessionIneligible)));
    assert_history_is_current(&storage, &team, &binding).await;

    let (moved, _, rows) = counted_rows(rebind(&storage, "second-session", true)).await;
    assert_eq!(moved.unwrap().retired_placements.len(), 1);
    assert!(rows < 20, "the rebind read {rows} Events");
    let second = SeatBinding {
        session_id: "second-session".into(),
        ..binding.clone()
    };
    assert_history_is_current(&storage, &team, &second).await;
    let recorded = storage.read_run_events(&team).await.unwrap();
    assert_eq!(
        recorded
            .iter()
            .filter(|row| matches!(
                row.entry.event.transition,
                RunTransition::RegisterMessageNotice { .. }
            ))
            .count(),
        1,
        "the Task added by another Storage must wake the new conversation"
    );

    // A Storage without a kept history reads and leaves an unreadable Team.
    let previous = crate::test_fixtures::replace_first_event_schema(&other, &team, 999)
        .await
        .unwrap();
    let cold = Storage::connect(url).await.unwrap();
    let refused = with_log_statement_registered(rebind(&other, "third-session", false)).await;
    assert!(matches!(refused, Err(LedgerError::TargetSessionIneligible)));
    let log = tempfile::NamedTempFile::new().unwrap();
    let unreadable = {
        // The default level, which the Server also uses.
        let subscriber = tracing_subscriber::fmt()
            .json()
            .with_writer(std::sync::Mutex::new(log.reopen().unwrap()))
            .finish();
        let _capture = tracing::subscriber::set_default(subscriber);
        rebind(&cold, "third-session", true).await
    };
    assert!(unreadable.unwrap().retired_placements.is_empty());
    let skipped: Vec<serde_json::Value> = std::fs::read_to_string(log.path())
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .filter(|line: &serde_json::Value| line["fields"]["team_id"] == team.0.as_str())
        .collect();
    assert_eq!(skipped.len(), 1, "the skipped Team must be reported");
    assert_eq!(skipped[0]["level"], "WARN");
    crate::test_fixtures::replace_first_event_schema(&other, &team, previous)
        .await
        .unwrap();
    assert_history_is_current(&cold, &team, &second).await;
}

#[tokio::test]
async fn sqlite_first_input_reads_the_team_once() {
    let fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    first_input_reads_the_team_once(fixture.url()).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_first_input_reads_the_team_once() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    first_input_reads_the_team_once(database.url()).await;
}

async fn first_input_reads_the_team_once(url: &str) {
    let storage = scan_storage(url).await;
    let other = Storage::connect(url).await.unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap();
    let binding = SeatBinding {
        session_id: String::new(),
        window_id: Some("fresh-window".into()),
        ..scan_binding("node", "pane")
    };
    let team = "waiting";
    seed(&storage, team, &binding, false).await;
    let cancel = |id: &str| {
        (
            format!("cancel:{id}"),
            RunTransition::CancelTask {
                task: TaskId(format!("task:{id}")),
                reason: "Not needed".into(),
            },
        )
    };
    // Candidates sort by ID here, so the closed Tasks come first.
    for (id, closed) in [("1", true), ("2", true), ("3", false), ("4", false)] {
        let (issued, task) = issue(id);
        let delivery = DeliveryId(format!("delivery:{id}"));
        let registered = RunTransition::RegisterDelivery {
            delivery: delivery.clone(),
            task: TaskId(format!("task:{id}")),
            destination: binding.clone(),
        };
        append_events(
            &storage,
            team,
            &binding,
            [(issued.clone(), task), (delivery.0.clone(), registered)],
        )
        .await;
        register_first_input(&storage, team, &delivery, &issued).await;
        if closed {
            append_events(&storage, team, &binding, [cancel(id)]).await;
        }
    }
    // Another Storage closes one more Task after this one kept the history.
    storage
        .with_run_history(&RunId(team.into()), |_, _| ())
        .await
        .unwrap();
    append_events(&other, team, &binding, [cancel("3")]).await;
    let (offer, reads) = counted(storage.claim_first_input("node", "pane", "fresh-window")).await;
    let offered = offer.unwrap().map(|offer| offer.delivery);
    assert_eq!((offered, reads), (Some("delivery:4".into()), 1));
}

async fn register_first_input(storage: &Storage, team: &str, delivery: &DeliveryId, issued: &str) {
    let sequence = storage
        .delivery_registration_sequence(&DeliveryId(issued.into()))
        .await
        .unwrap()
        .unwrap();
    let mut tx = ledger_write!(storage).await.unwrap();
    let (_, RunTransition::IssueTask { task, .. }) = issue(issued) else {
        unreachable!()
    };
    let team = RunId(team.into());
    messages::direct::first_input::register(&mut tx, &team, &task, delivery, sequence)
        .await
        .unwrap();
    tx.finish(Ok(())).await.unwrap();
}

#[tokio::test]
async fn sqlite_kept_team_readers_load_only_new_events() {
    let fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    kept_team_readers_load_only_new_events(fixture.url()).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_kept_team_readers_load_only_new_events() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    kept_team_readers_load_only_new_events(database.url()).await;
}

/// Run one reader after another Storage has added an Event. It must see that
/// Event without reading the Events this Storage already keeps.
async fn reads_only_new<T>(
    (storage, other): (&Storage, &Storage),
    (team, binding): (&RunId, &SeatBinding),
    label: &str,
    read: impl Future<Output = T>,
) -> T {
    storage.with_run_history(team, |_, _| ()).await.unwrap();
    let added = RunTransition::RecordMessage {
        by: MemberId("member".into()),
    };
    append_events(other, &team.0, binding, [(format!("new-{label}"), added)]).await;
    let ((value, _, decoded), streamed) =
        directory_trial::counted_streamed_rows(counted_rows(read)).await;
    let rows = decoded.max(streamed);
    assert!((1..20).contains(&rows), "{label} read {rows} Events");
    value
}

async fn kept_team_readers_load_only_new_events(url: &str) {
    let storage = scan_storage(url).await;
    let other = Storage::connect(url).await.unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap();
    crate::test_fixtures::seed_enrolled_worker(&storage, "node", ORIGIN, &CREDENTIAL)
        .await
        .unwrap();
    let binding = scan_binding("node", "pane");
    let team = RunId("kept".into());
    let member = MemberId("member".into());
    let name = TeamName::parse("kept-name").unwrap();
    seed_placement(
        &storage,
        &team.0,
        "operator",
        Some(name.clone()),
        &binding,
        false,
    )
    .await;
    storage
        .remember_direct_window("node", "pane", &binding.session_id, "window")
        .await
        .unwrap();
    let messages = (0..200).map(|index| {
        let by = member.clone();
        (
            format!("message-{index}"),
            RunTransition::RecordMessage { by },
        )
    });
    append_events(&storage, &team.0, &binding, messages).await;
    let failed = DeliveryId("delivery:failed".into());
    append_events(
        &storage,
        &team.0,
        &binding,
        [
            issue("failed"),
            (
                failed.0.clone(),
                RunTransition::RegisterDelivery {
                    delivery: failed.clone(),
                    task: TaskId("task:failed".into()),
                    destination: binding.clone(),
                },
            ),
            (
                "defer-failed".into(),
                RunTransition::DeferDelivery {
                    delivery: failed.clone(),
                    generation: None,
                    reason: DeliveryDeferralReason::BindingChanged,
                },
            ),
            issue("closed"),
            (
                "result-closed".into(),
                RunTransition::RecordReport {
                    task: TaskId("task:closed".into()),
                    report: azami_formation::Report {
                        id: azami_formation::ReportId("report:closed".into()),
                        by: member.clone(),
                        kind: azami_formation::ReportKind::Result,
                    },
                },
            ),
        ],
    )
    .await;
    let mut tx = ledger_write!(&storage).await.unwrap();
    let history = tx.0.current_writer_history(&team).await.unwrap();
    messages::direct::register_task_failure(&mut tx, history.projection().unwrap(), &failed, false)
        .await
        .unwrap()
        .unwrap();
    let now = database_time_ms(&mut tx).await.unwrap();
    let sql = "UPDATE azami_ledger_events SET occurred_at = $1
         WHERE run_id = $2 AND event_type = 'assignment_issued'";
    match tx.connection() {
        LedgerConnection::Sqlite(conn) => {
            let update = sqlx::query(sql).bind(now).bind(&team.0);
            update.execute(conn).await.map(|_| ()).unwrap();
        }
        LedgerConnection::Postgres(conn) => {
            let update = sqlx::query(sql).bind(now).bind(&team.0);
            update.execute(conn).await.map(|_| ()).unwrap();
        }
    }
    let close = NewLedgerEvent {
        event_id: "close-task".into(),
        command_id: Some("close-command".into()),
        occurred_at: now,
        source_at: None,
        actor: LedgerActor {
            member: Some(member.clone()),
            role: history.projection().unwrap().member_role(&member).cloned(),
            session_id: Some(binding.session_id.clone()),
            ..LedgerActor::default()
        },
        node_id: None,
        causation_id: None,
        event: RunEvent {
            run: team.clone(),
            transition: RunTransition::CloseTask {
                by: member.clone(),
                task: TaskId("task:closed".into()),
            },
        },
    };
    let sequence = append(tx.connection(), &close, None, None, None)
        .await
        .unwrap();
    record_command_range(tx.connection(), "close-command", &team, &[sequence])
        .await
        .unwrap();
    tx.finish(Ok(())).await.unwrap();

    let stores = (&storage, &other);
    let seat = (&team, &binding);
    let credential = (ORIGIN, &CREDENTIAL);
    let query = |team_name| MemberEntryQuery {
        binding: &binding,
        team: None,
        team_name,
        authorize: None,
        allow_ended_coordinator: false,
        infer_task: false,
    };
    for (label, team_name) in [("entry by name", Some(&name)), ("entry by seat", None)] {
        let entry = storage.with_member_entry(query(team_name), credential, Ok);
        let placements = reads_only_new(stores, seat, label, entry).await.unwrap();
        assert_eq!(placements.len(), 1, "{label}");
        assert_eq!(placements[0].seat.run, team, "{label}");
    }
    let recorded = storage.with_member_command_reconciliation(
        query(None),
        credential,
        "close-command",
        None,
        Ok,
    );
    let recorded = reads_only_new(stores, seat, "recorded command", recorded).await;
    assert!(matches!(
        recorded.unwrap(),
        Some((_, RecordedMemberCommand::TaskClose { .. }))
    ));
    let directory = storage.read_team_directory_snapshot();
    let directory = reads_only_new(stores, seat, "Operator directory", directory).await;
    assert_eq!(directory.unwrap().len(), 1);
    let status = storage.with_status_history(StatusHistoryTarget::Team(&team, None), |_, rows| {
        Ok::<_, ()>((
            rows.iter().next_back().unwrap().entry.event_id.clone(),
            false,
        ))
    });
    let status = reads_only_new(stores, seat, "Operator status", status).await;
    assert_eq!(status.unwrap().unwrap().unwrap().0, "new-Operator status");
    let failure = storage.claim_direct_offer(
        "non-delivery:task-notice:task:failed",
        "node",
        "window",
        &binding.session_id,
        &member,
        "failure-notice",
    );
    let failure = reads_only_new(stores, seat, "Task failure notice", failure).await;
    assert!(failure.unwrap().is_some());
    let loaded = reads_only_new(stores, seat, "Team projection", storage.read_team(&team)).await;
    let (run, sequence) = loaded.unwrap().unwrap();
    let rows = storage.read_run_events(&team).await.unwrap();
    assert_eq!(sequence, rows.last().unwrap().sequence);
    let events: Vec<_> = rows.into_iter().map(|row| row.entry.event).collect();
    assert_eq!(run, Run::replay(&events).unwrap());

    // Long replays of other Teams hold both slots. A kept Team still answers.
    let _first = storage
        .writer_histories
        .acquire_replay_slot()
        .await
        .unwrap();
    let _second = storage
        .writer_histories
        .acquire_replay_slot()
        .await
        .unwrap();
    let shown = async {
        let by_id = MemberEntryQuery {
            team: Some(&team),
            ..query(None)
        };
        for query in [by_id, query(Some(&name))] {
            let placements = storage
                .with_member_entry_authority(
                    query,
                    credential,
                    MemberEntryAccess::SharedReadSnapshot,
                    false,
                    |_, _| true,
                    |placements, _, _| Ok(placements),
                )
                .await
                .unwrap();
            assert_eq!(placements.len(), 1);
        }
        let status = StatusHistoryTarget::Team(&team, None);
        let shown = storage.with_status_history(status, |_, _| Ok::<_, ()>(((), true)));
        assert!(shown.await.unwrap().is_some());
    };
    tokio::time::timeout(std::time::Duration::from_secs(10), shown)
        .await
        .expect("a kept Team must not wait for a replay slot");
}

#[tokio::test]
async fn sqlite_unreadable_team_does_not_stop_other_rebinds() {
    let fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    unreadable_team_does_not_stop_other_rebinds(fixture.url()).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_unreadable_team_does_not_stop_other_rebinds() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    unreadable_team_does_not_stop_other_rebinds(database.url()).await;
}

async fn unreadable_team_does_not_stop_other_rebinds(url: &str) {
    let storage = scan_storage(url).await;
    let _reader = storage.register_ledger_reader().await.unwrap();
    crate::test_fixtures::seed_enrolled_worker(&storage, "node", ORIGIN, &CREDENTIAL)
        .await
        .unwrap();
    let binding = scan_binding("node", "pane");
    let [broken, healthy] = ["a-broken", "b-healthy"].map(|id| RunId(id.into()));
    for team in [&broken, &healthy] {
        seed(&storage, &team.0, &binding, false).await;
    }
    storage
        .remember_direct_window("node", "pane", &binding.session_id, "window")
        .await
        .unwrap();
    let before = storage.read_run_latest_sequence(&broken).await.unwrap();
    let version = crate::test_fixtures::replace_first_event_schema(&storage, &broken, 999)
        .await
        .unwrap();
    let destination = SeatBinding {
        session_id: "second-session".into(),
        ..binding.clone()
    };
    let source = || ObservedRebindSource::Native {
        continues: Some(|_, _, _| true),
        moved: None,
        replaced: &[],
        current_windows: None,
        checked_snapshot: false,
    };
    let rebind = async |window: &str| {
        // A new Storage has no kept history that could hide the damage.
        Storage::connect(url)
            .await
            .unwrap()
            .rebind_observed_window(
                &destination,
                (Some(window), "second-session", source()),
                (ORIGIN, &CREDENTIAL),
                |_| async { Some(()) },
            )
            .await
            .unwrap()
            .retired_placements
            .len()
    };
    // A move to another window is refused. That check reads both Teams too.
    assert_eq!(rebind("other-window").await, 0);
    assert_eq!(rebind("window").await, 1);
    assert_history_is_current(&storage, &healthy, &destination).await;
    let after = storage.read_run_latest_sequence(&broken).await.unwrap();
    assert_eq!(after, before, "the unreadable Team must stay unchanged");

    // The skipped seat moves once its Team can be read again.
    crate::test_fixtures::replace_first_event_schema(&storage, &broken, version)
        .await
        .unwrap();
    assert_eq!(rebind("window").await, 1);
    assert_history_is_current(&storage, &broken, &destination).await;
}

#[tokio::test]
async fn sqlite_writer_sees_a_commit_made_while_it_waited() {
    let fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    writer_sees_a_commit_made_while_it_waited(fixture.url()).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_writer_sees_a_commit_made_while_it_waited() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    writer_sees_a_commit_made_while_it_waited(database.url()).await;
}

/// Hold the writer on another connection with an uncommitted Task, start the
/// operation, and commit only once the operation waits for the writer.
async fn commit_while_waiting<T>(
    other: &Storage,
    team: &RunId,
    (event_id, transition): (String, RunTransition),
    operation: impl Future<Output = T>,
) -> T {
    let mut writer = other.begin_ledger_write().await.unwrap();
    let event = NewLedgerEvent {
        event_id,
        command_id: None,
        occurred_at: 1,
        source_at: None,
        actor: LedgerActor::default(),
        node_id: None,
        causation_id: None,
        event: RunEvent {
            run: team.clone(),
            transition,
        },
    };
    let operator = SeatingActor::Operator {
        operator_id: "operator".into(),
    };
    let actor = matches!(event.event.transition, RunTransition::End).then_some(&operator);
    append(writer.connection(), &event, actor, None, None)
        .await
        .unwrap();
    let acquiring = Arc::new(tokio::sync::Notify::new());
    let operation =
        crate::writer_diagnostics::TEST_WRITER_ACQUIRING.scope(Arc::clone(&acquiring), operation);
    tokio::pin!(operation);
    tokio::select! {
        _ = &mut operation => panic!("the operation did not wait for the writer"),
        () = acquiring.notified() => {}
    }
    writer.finish(Ok(())).await.unwrap();
    operation.await
}

async fn writer_sees_a_commit_made_while_it_waited(url: &str) {
    let storage = scan_storage(url).await;
    let other = Storage::connect(url).await.unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap();
    crate::test_fixtures::seed_enrolled_worker(&storage, "node", ORIGIN, &CREDENTIAL)
        .await
        .unwrap();
    let binding = scan_binding("node", "pane");
    let team = RunId("waiting".into());
    let name = TeamName::parse("waiting-name").unwrap();
    seed_placement(
        &storage,
        &team.0,
        "operator",
        Some(name.clone()),
        &binding,
        false,
    )
    .await;
    storage
        .remember_direct_window("node", "pane", &binding.session_id, "window")
        .await
        .unwrap();
    storage.with_run_history(&team, |_, _| ()).await.unwrap();

    // Only the Task committed during the wait makes this move register a notice.
    let moved_binding = SeatBinding {
        session_id: "second-session".into(),
        ..binding.clone()
    };
    let source = ObservedRebindSource::Native {
        continues: Some(|_, _, _| true),
        moved: None,
        replaced: &[],
        current_windows: None,
        checked_snapshot: false,
    };
    let rebind = storage.rebind_observed_window(
        &moved_binding,
        (Some("window"), "second-session", source),
        (ORIGIN, &CREDENTIAL),
        |_| async { Some(()) },
    );
    let moved = commit_while_waiting(&other, &team, issue("by-rebind"), rebind).await;
    assert_eq!(moved.unwrap().retired_placements.len(), 1);
    let recorded = storage.read_run_events(&team).await.unwrap();
    let notices = recorded.iter().filter(|row| {
        matches!(
            row.entry.event.transition,
            RunTransition::RegisterMessageNotice { .. }
        )
    });
    assert_eq!(notices.count(), 1, "the rebind used an older history");
    assert_history_is_current(&storage, &team, &moved_binding).await;

    for (id, team_name) in [("by-name", Some(&name)), ("by-seat", None)] {
        let query = MemberEntryQuery {
            binding: &moved_binding,
            team: None,
            team_name,
            authorize: None,
            allow_ended_coordinator: false,
            infer_task: false,
        };
        let task = TaskId(format!("task:{id}"));
        let entry = storage.with_member_entry_authority(
            query,
            (ORIGIN, &CREDENTIAL),
            MemberEntryAccess::WriterFence,
            false,
            |run, _| run.task(&task).is_some(),
            |placements, _, authorized| Ok((placements.len(), authorized)),
        );
        let admitted = commit_while_waiting(&other, &team, issue(id), entry).await;
        assert_eq!(admitted.unwrap(), (1, true), "{id} used an older history");
    }

    // A move that the Operator requests.
    let member = MemberId("member".into());
    let authority = || crate::RebindAuthority::Owner("operator");
    let (_, previous) = storage
        .read_rebind_placement(&team, &authority(), &member)
        .await
        .unwrap();
    let third = SeatBinding {
        session_id: "third-session".into(),
        ..binding.clone()
    };
    let requested = storage.rebind_member_with_delivery(
        crate::MemberRebind {
            run: &team,
            member: &member,
            previous_placement: &previous,
            destination: &third,
            binding_revision: "third",
            command_id: "requested-rebind",
            occurred_at: 2,
        },
        authority(),
        crate::RebindDelivery::Native,
        async |_, _| Ok(((), Ok(None))),
    );
    let requested = commit_while_waiting(&other, &team, issue("by-request"), requested).await;
    let task = TaskId("task:by-request".into());
    assert!(
        requested.unwrap().projection.task(&task).is_some(),
        "the requested rebind used an older history"
    );
    assert_history_is_current(&storage, &team, &third).await;

    // A reconnection that the Member requests while another writer ends its Team.
    let ended = RunId("ending".into());
    let source = scan_binding("node", "ending-pane");
    seed(&storage, &ended.0, &source, false).await;
    storage.with_run_history(&ended, |_, _| ()).await.unwrap();
    let destination = SeatBinding {
        session_id: "next-session".into(),
        ..source.clone()
    };
    let sources = std::collections::BTreeMap::from([(
        source.session_id.clone(),
        crate::reconnect::SourceState::Ended,
    )]);
    let reconnect = storage.reconnect_member(
        (ORIGIN, &CREDENTIAL),
        crate::reconnect::ReconnectWrite {
            command: "reconnect",
            team: Some(&ended),
            member: &member,
            destination: &destination,
            revision: "next",
            sources: &sources,
            occurred_at: 3,
        },
        async |_| ((), Ok(None)),
    );
    let ending = ("ended".into(), RunTransition::End);
    let refused = commit_while_waiting(&other, &ended, ending, reconnect).await;
    assert_eq!(
        refused.unwrap(),
        crate::reconnect::ReconnectOutcome::NoPlacement,
        "the reconnection used an older history"
    );
}

#[tokio::test]
async fn sqlite_managed_restart_sees_a_task_issued_while_it_waited() {
    let fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    managed_restart_sees_a_task_issued_while_it_waited(fixture.url()).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_managed_restart_sees_a_task_issued_while_it_waited() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    managed_restart_sees_a_task_issued_while_it_waited(database.url()).await;
}

async fn managed_restart_sees_a_task_issued_while_it_waited(url: &str) {
    use crate::managed_restart::{ExitedLaunch, RestartIntent};

    let storage = scan_storage(url).await;
    let other = Storage::connect(url).await.unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap();
    crate::test_fixtures::seed_enrolled_worker(&storage, "node", ORIGIN, &CREDENTIAL)
        .await
        .unwrap();
    let team = RunId("restarting".into());
    let seats = messages::tests::team_seats(
        &team.0,
        None,
        [
            ("lead", "node", 1),
            ("idle", "node", 1),
            ("busy", "node", 1),
        ],
    );
    messages::tests::seed_team_seats(&storage, &team, "operator", None, &seats).await;
    storage.with_run_history(&team, |_, _| ()).await.unwrap();
    let [lead, idle, busy] = seats.map(|seat| (seat.placement.seat.member, seat.binding));
    let restart = |command: &'static str, member: &MemberId| {
        let (storage, team, lead, member) = (&storage, &team, &lead, member.clone());
        async move {
            storage
                .managed_restart_request(
                    (command, &member),
                    (team, &lead.0, &lead.1, (ORIGIN, &CREDENTIAL)),
                    Some(RestartIntent {
                        successor_session: "successor-session",
                        successor_member: "successor",
                        origin: ORIGIN,
                    }),
                    None,
                    |binding| {
                        Ok(ExitedLaunch {
                            parent: format!("parent-of-{}", binding.session_id),
                            session: binding.session_id.clone(),
                        })
                    },
                    |_| Ok(()),
                )
                .await
        }
    };
    let task = |id: &str, member: &MemberId| {
        (
            id.to_owned(),
            RunTransition::IssueTask {
                by: lead.0.clone(),
                task: Task {
                    id: TaskId(format!("task:{id}")),
                    member: member.clone(),
                    summary: "Work that must survive a restart".into(),
                    touching: vec![],
                    acceptance: vec!["Report once".into()],
                },
            },
        )
    };
    // Another Member's Task leaves this restart available.
    let reserved = commit_while_waiting(
        &other,
        &team,
        task("other-work", &busy.0),
        restart("restart-idle", &idle.0),
    )
    .await;
    assert_eq!(reserved.unwrap().unwrap().phase, "reserved");
    let refused = commit_while_waiting(
        &other,
        &team,
        task("late-work", &idle.0),
        restart("restart-again", &idle.0),
    )
    .await;
    assert!(
        matches!(refused, Err(LedgerError::ManagedRestartWorkUnresolved)),
        "the restart used an older history: {refused:?}"
    );
}

#[tokio::test]
async fn sqlite_first_rebind_reads_the_team_without_the_writer() {
    let fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    first_rebind_reads_the_team_without_the_writer(fixture.url()).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_first_rebind_reads_the_team_without_the_writer() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    first_rebind_reads_the_team_without_the_writer(database.url()).await;
}

/// Start the operation while long replays hold both slots. Another connection
/// must be able to write before the operation reads its Team.
async fn write_during_first_read<T: Send + 'static>(
    storage: &Storage,
    other: &Storage,
    (team, binding): (&RunId, &SeatBinding),
    event: (String, RunTransition),
    operation: impl Future<Output = T> + Send + 'static,
) -> T {
    storage.writer_histories.forget_fixture_prefixes();
    let slots = (
        storage
            .writer_histories
            .acquire_replay_slot()
            .await
            .unwrap(),
        storage
            .writer_histories
            .acquire_replay_slot()
            .await
            .unwrap(),
    );
    let mut operation = tokio::spawn(operation);
    tokio::time::timeout(std::time::Duration::from_millis(300), &mut operation)
        .await
        .err()
        .expect("the operation must still be reading the Team");
    tokio::time::timeout(
        std::time::Duration::from_secs(5),
        append_events(other, &team.0, binding, [event]),
    )
    .await
    .expect("the first read must not hold the writer");
    drop(slots);
    operation.await.unwrap()
}

async fn first_rebind_reads_the_team_without_the_writer(url: &str) {
    let storage = Arc::new(scan_storage(url).await);
    let other = Storage::connect(url).await.unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap();
    crate::test_fixtures::seed_enrolled_worker(&storage, "node", ORIGIN, &CREDENTIAL)
        .await
        .unwrap();
    let mut seat = scan_binding("node", "pane");
    let team = RunId("first-read".into());
    seed(&storage, &team.0, &seat, false).await;
    storage
        .remember_direct_window("node", "pane", &seat.session_id, "window")
        .await
        .unwrap();
    for (kind, confirmed) in [
        ("refused", false),
        ("native", true),
        ("ended", true),
        ("owned", true),
    ] {
        let destination = SeatBinding {
            session_id: format!("{kind}-session"),
            ..seat.clone()
        };
        let from = SeatBinding {
            window_id: Some("window".into()),
            ..seat.clone()
        };
        let (moving, to) = (Arc::clone(&storage), destination.clone());
        let rebind = async move {
            let source = match kind {
                "ended" => ObservedRebindSource::Ended(&from),
                "owned" => ObservedRebindSource::Owned {
                    ended_session: &from.session_id,
                    delivery: crate::RebindDelivery::Native,
                },
                _ => ObservedRebindSource::Native {
                    continues: Some(|_, _, _| true),
                    moved: None,
                    replaced: &[],
                    current_windows: None,
                    checked_snapshot: true,
                },
            };
            moving
                .rebind_observed_window(
                    &to,
                    (Some("window"), &to.session_id, source),
                    (ORIGIN, &CREDENTIAL),
                    |_| async move { confirmed.then_some(()) },
                )
                .await
        };
        let id = format!("during-{kind}");
        let during = (&team, &seat);
        let moved = write_during_first_read(&storage, &other, during, issue(&id), rebind).await;
        if confirmed {
            assert_eq!(moved.unwrap().retired_placements.len(), 1, "{kind}");
            seat = destination;
        } else {
            assert!(matches!(moved, Err(LedgerError::TargetSessionIneligible)));
            // The refused move still keeps what it read.
            assert!(!storage.must_replay(&team));
        }
        assert_history_is_current(&storage, &team, &seat).await;
    }
}

#[tokio::test]
async fn sqlite_repeated_writes_reuse_what_they_read() {
    let fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    repeated_writes_reuse_what_they_read(fixture.url()).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_repeated_writes_reuse_what_they_read() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    repeated_writes_reuse_what_they_read(database.url()).await;
}

async fn repeated_writes_reuse_what_they_read(url: &str) {
    let setup = scan_storage(url).await;
    let _reader = setup.register_ledger_reader().await.unwrap();
    crate::test_fixtures::seed_enrolled_worker(&setup, "node", ORIGIN, &CREDENTIAL)
        .await
        .unwrap();
    let binding = scan_binding("node", "pane");
    let [broken, first, second] = ["a-broken", "b-first", "c-second"].map(|id| RunId(id.into()));
    for team in [&broken, &first, &second] {
        seed(&setup, &team.0, &binding, false).await;
        let messages = (0..50).map(|index| {
            let by = MemberId("member".into());
            (
                format!("{}-message-{index}", team.0),
                RunTransition::RecordMessage { by },
            )
        });
        append_events(&setup, &team.0, &binding, messages).await;
    }
    setup
        .remember_direct_window("node", "pane", &binding.session_id, "window")
        .await
        .unwrap();
    crate::test_fixtures::replace_first_event_schema(&setup, &broken, 999)
        .await
        .unwrap();

    let rebind_with = async |storage: &Storage, window: &str, session: &str| {
        let destination = SeatBinding {
            session_id: session.into(),
            ..binding.clone()
        };
        let source = ObservedRebindSource::Native {
            continues: Some(|_, _, _| true),
            moved: None,
            replaced: &[],
            current_windows: None,
            checked_snapshot: false,
        };
        let moved = storage.rebind_observed_window(
            &destination,
            (Some(window), session, source),
            (ORIGIN, &CREDENTIAL),
            |_| async { Some(()) },
        );
        let (moved, _, rows) = counted_rows(moved).await;
        (moved.unwrap().retired_placements.len(), rows)
    };
    let first = Storage::connect(url).await.unwrap();
    let refused = rebind_with(&first, "other-window", "second-session");
    assert_eq!(with_log_statement_registered(refused).await.0, 0);
    let storage = Storage::connect(url).await.unwrap();
    let rebind = async |session: &str| rebind_with(&storage, "window", session).await;
    let log = tempfile::NamedTempFile::new().unwrap();
    let _capture = tracing::subscriber::set_default(
        tracing_subscriber::fmt()
            .json()
            .with_writer(std::sync::Mutex::new(log.reopen().unwrap()))
            .finish(),
    );
    let warnings = || {
        std::fs::read_to_string(log.path())
            .unwrap()
            .lines()
            .filter(|line| line.contains("Skipping unreadable Team"))
            .count()
    };

    let (moved, rows) = rebind("second-session").await;
    assert_eq!(moved, 2);
    assert!(
        rows > 150,
        "a new Storage reads every Team, but read {rows}"
    );
    // The heartbeat repeats this while the unreadable Team keeps its seat.
    let (moved, rows) = rebind("second-session").await;
    assert_eq!(moved, 0);
    assert_eq!(rows, 0, "an unchanged unreadable Team was read again");
    assert_eq!(warnings(), 1);
    let (moved, rows) = rebind("third-session").await;
    assert_eq!(moved, 2);
    assert!(rows < 20, "a write forgot all but its last Team: {rows}");
    assert_eq!(warnings(), 1);

    // A newer Event is a reason to read the Team again.
    append_events(
        &setup,
        &broken.0,
        &binding,
        [(
            "after-damage".into(),
            RunTransition::RecordMessage {
                by: MemberId("member".into()),
            },
        )],
    )
    .await;
    let (moved, rows) = rebind("third-session").await;
    assert_eq!(moved, 0);
    assert!(rows > 50, "the changed Team was not read again: {rows}");
    assert_eq!(warnings(), 2);
}

#[tokio::test]
async fn sqlite_recorded_command_survives_a_later_unreadable_event() {
    let fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    recorded_command_survives_a_later_unreadable_event(fixture.url()).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_recorded_command_survives_a_later_unreadable_event() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    recorded_command_survives_a_later_unreadable_event(database.url()).await;
}

async fn recorded_command_survives_a_later_unreadable_event(url: &str) {
    let storage = scan_storage(url).await;
    let _reader = storage.register_ledger_reader().await.unwrap();
    let binding = scan_binding("node", "pane");
    let team = RunId("retried".into());
    seed(&storage, &team.0, &binding, false).await;
    append_events(&storage, &team.0, &binding, [issue("retried")]).await;
    let recorded = storage.read_run_events(&team).await.unwrap();
    let entry = recorded.last().unwrap().entry.clone();
    let mut tx = ledger_write!(&storage).await.unwrap();
    let sequence = recorded.last().unwrap().sequence;
    record_command_range(tx.connection(), "retried", &team, &[sequence])
        .await
        .unwrap();
    tx.finish(Ok(())).await.unwrap();
    let retry = std::slice::from_ref(&entry);
    let answer = storage.append_run_command(retry).await.unwrap();

    // Another Storage adds an Event that this version cannot read.
    let other = Storage::connect(url).await.unwrap();
    append_events(&other, &team.0, &binding, [issue("later")]).await;
    replace_discovery_payload(&other, "later", "{").await;
    assert!(storage.read_run_events(&team).await.is_err());

    let (kept, _, rows) = counted_rows(storage.append_run_command(retry)).await;
    assert_eq!(kept.unwrap(), answer);
    assert_eq!(rows, 0, "the kept history already holds the command");
    let cold = Storage::connect(url).await.unwrap();
    assert_eq!(cold.append_run_command(retry).await.unwrap(), answer);
}

#[tokio::test]
async fn sqlite_rolled_back_savepoint_leaves_no_history() {
    let fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    rolled_back_savepoint_leaves_no_history(fixture.url()).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_rolled_back_savepoint_leaves_no_history() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    rolled_back_savepoint_leaves_no_history(database.url()).await;
}

async fn rolled_back_savepoint_leaves_no_history(url: &str) {
    let storage = scan_storage(url).await;
    let _reader = storage.register_ledger_reader().await.unwrap();
    let binding = scan_binding("node", "pane");
    let team = RunId("rolled-back".into());
    seed(&storage, &team.0, &binding, false).await;
    storage.with_run_history(&team, |_, _| ()).await.unwrap();

    let mut tx = ledger_write!(&storage).await.unwrap();
    let sql = "SAVEPOINT fixture";
    match tx.connection() {
        LedgerConnection::Sqlite(conn) => sqlx::query(sql).execute(conn).await.map(|_| ()),
        LedgerConnection::Postgres(conn) => sqlx::query(sql).execute(conn).await.map(|_| ()),
    }
    .unwrap();
    let (event_id, transition) = issue("withdrawn");
    let withdrawn = NewLedgerEvent {
        event_id,
        command_id: None,
        occurred_at: 1,
        source_at: None,
        actor: LedgerActor::default(),
        node_id: None,
        causation_id: None,
        event: RunEvent {
            run: team.clone(),
            transition,
        },
    };
    append(tx.connection(), &withdrawn, None, None, None)
        .await
        .unwrap();
    let task = TaskId("task:withdrawn".into());
    let seen = tx.0.current_writer_history(&team).await.unwrap();
    assert!(seen.projection().unwrap().task(&task).is_some());
    drop(seen);
    tx.0.rollback_to_savepoint("ROLLBACK TO SAVEPOINT fixture")
        .await
        .unwrap();
    // The same writer must not decide from the withdrawn Task either.
    let after = tx.0.current_writer_history(&team).await.unwrap();
    assert!(after.projection().unwrap().task(&task).is_none());
    drop(after);
    tx.finish(Ok(())).await.unwrap();

    // SQLite can give the withdrawn sequence to this Event.
    append_events(&storage, &team.0, &binding, [issue("recorded")]).await;
    assert_history_is_current(&storage, &team, &binding).await;
}
