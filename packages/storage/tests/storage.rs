use std::time::Duration;

use azami_formation::{
    FormationDefinition, MemberId, Report, ReportId, ReportKind, RoleId, Run, RunEvent, RunId,
    RunStart, RunTransition, Task, TaskId,
};
use azami_storage::{
    Backend, ConnectionFailure, LedgerActor, LedgerError, MigrationMode, NewLedgerEvent, Storage,
    StorageError,
};
use proptest::prelude::*;
use sqlx::{Connection, SqliteConnection};

#[tokio::test]
async fn stalled_postgres_connection_keeps_the_supplied_deadline_cause() {
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let url = format!(
        "postgres://azami:private-value@{}/ledger?sslmode=disable",
        listener.local_addr().unwrap()
    );
    let error = Storage::connect_with_timeout(&url, Duration::from_millis(100))
        .await
        .err()
        .unwrap();
    assert_eq!(
        error,
        StorageError::Connect(Backend::Postgres, ConnectionFailure::Timeout)
    );
    assert!(!error.to_string().contains("private-value"));
}

// SQLite connection and migration

const STARTUP: MigrationMode = MigrationMode::Startup {
    budget: azami_storage::MIGRATION_STARTUP_BUDGET,
};

#[tokio::test]
async fn creates_and_migrates_a_file_database() {
    let directory = tempfile::Builder::new()
        .prefix("azami-storage-")
        .tempdir()
        .unwrap();
    let database = directory.path().join("azami.sqlite");
    let url = format!("sqlite://{}?mode=rwc", database.display());

    let storage = Storage::connect(&url).await.unwrap();
    let second = Storage::connect(&url).await.unwrap();
    let (first, second) = tokio::join!(storage.migrate(STARTUP), second.migrate(STARTUP));
    first.unwrap();
    second.unwrap();
    assert!(database.metadata().unwrap().len() > 0);

    let reopened = Storage::connect(&url).await.unwrap();
    reopened.migrate(STARTUP).await.unwrap();
}

#[tokio::test]
async fn rejects_migration_on_an_uninitialized_read_only_database() {
    let directory = tempfile::Builder::new()
        .prefix("azami-storage-")
        .tempdir()
        .unwrap();
    let database = directory.path().join("azami.sqlite");
    std::fs::File::create(&database).unwrap();
    let url = format!("sqlite://{}?mode=ro", database.display());
    let storage = Storage::connect(&url).await.unwrap();

    assert_eq!(
        storage.migrate(STARTUP).await,
        Err(StorageError::Migrate(
            Backend::Sqlite,
            azami_storage::MigrationFailure::Apply,
        ))
    );
}

#[tokio::test]
async fn reports_an_unavailable_sqlite_file() {
    let directory = tempfile::Builder::new()
        .prefix("azami-storage-")
        .tempdir()
        .unwrap();
    let database = directory.path().join("missing").join("azami.sqlite");
    let url = format!("sqlite://{}?mode=rwc", database.display());

    let error = Storage::connect(&url).await.err().unwrap();
    assert_eq!(
        error,
        StorageError::Connect(Backend::Sqlite, ConnectionFailure::FileInaccessible)
    );
    assert!(error.to_string().contains("Check the file path"));
    assert!(!error.to_string().contains(database.to_str().unwrap()));
}

// Ledger replay

#[tokio::test]
async fn rebuilds_legacy_run_and_assignment_from_reopened_sqlite_ledger() {
    let directory = tempfile::Builder::new()
        .prefix("azami-storage-")
        .tempdir()
        .unwrap();
    let url = format!(
        "sqlite://{}?mode=rwc",
        directory.path().join("ledger.db").display()
    );
    let storage = Storage::connect(&url).await.unwrap();
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let run_id = RunId("run-1".into());
    let lead = MemberId("lead".into());
    let original = MemberId("original".into());
    let successor = MemberId("successor".into());
    let worker = RoleId("worker".into());
    let task = TaskId("assignment-1".into());
    let start = RunStart {
        definition: FormationDefinition::from_toml(
            "version = 1\nid = 'team'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n[[roles]]\nid = 'worker'\n",
        ).unwrap(),
        definition_digest: "fixture-digest".into(),
        azami_version: "0.1.0".into(),
        policy_version: "1".into(),
        enrolled_create: None,
    };
    let mut live = Run::start(run_id.clone(), start.clone()).unwrap();
    let transitions = [
        RunTransition::Start(Box::new(start.clone())),
        RunTransition::SeatMember {
            member: lead.clone(),
            role: RoleId("lead".into()),
        },
        RunTransition::SeatMember {
            member: original.clone(),
            role: worker.clone(),
        },
        RunTransition::IssueTask {
            by: lead.clone(),
            task: Task {
                id: task.clone(),
                member: original.clone(),
                summary: "Check the example".into(),
                touching: vec![],
                acceptance: vec!["The example runs".into()],
            },
        },
        RunTransition::AcknowledgeTask {
            by: original,
            task: task.clone(),
        },
        RunTransition::SeatMember {
            member: successor.clone(),
            role: worker.clone(),
        },
        RunTransition::HandoverTask {
            by: lead.clone(),
            task: task.clone(),
            successor: successor.clone(),
        },
        RunTransition::AcknowledgeTask {
            by: successor.clone(),
            task: task.clone(),
        },
        RunTransition::RecordReport {
            task: task.clone(),
            report: Report {
                id: ReportId("report-1".into()),
                kind: ReportKind::Result,
                by: successor.clone(),
            },
        },
        RunTransition::CloseTask {
            by: lead,
            task: task.clone(),
        },
    ];
    let mut expected = Vec::new();
    for (index, transition) in transitions.into_iter().enumerate() {
        let event = RunEvent {
            run: run_id.clone(),
            transition,
        };
        if index != 0 {
            live.apply(&event).unwrap();
        }
        let entry = NewLedgerEvent {
            event_id: format!("event-{index}"),
            occurred_at: 1_000,
            source_at: Some(900),
            actor: LedgerActor {
                expected_placement_event: None,
                member: event.transition.acting_member().cloned(),
                role: Some(worker.clone()),
                session_id: Some("session-1".into()),
            },
            node_id: Some("node-1".into()),
            command_id: Some(format!("command-{index}")),
            causation_id: (index > 0).then(|| format!("event-{}", index - 1)),
            event,
        };
        if matches!(entry.event.transition, RunTransition::IssueTask { .. }) {
            let mut contradictory = entry.clone();
            contradictory.actor.member = Some(MemberId("another-member".into()));
            assert_eq!(
                storage.append_run_event(&contradictory).await,
                Err(LedgerError::InvalidEvent)
            );
        }
        let sequence = storage.append_run_event(&entry).await.unwrap();
        expected.push((sequence, entry));
        if index == 0 {
            let mut interleaved = expected[0].1.clone();
            interleaved.event_id = "other-event".into();
            interleaved.command_id = Some("other-command".into());
            interleaved.event.run = RunId("run-2".into());
            storage.append_run_event(&interleaved).await.unwrap();
        }
    }
    assert_eq!(
        storage.append_run_event(&expected[0].1).await,
        Ok(expected[0].0)
    );
    drop(storage);

    let reopened = Storage::connect(&url).await.unwrap();
    reopened.migrate(MigrationMode::Explicit).await.unwrap();
    let records = reopened.read_run_events(&run_id).await.unwrap();
    assert_eq!(records.len(), expected.len());
    assert!(records[1].sequence > records[0].sequence + 1);
    for (actual, (sequence, entry)) in records.iter().zip(expected) {
        assert_eq!(actual.sequence, sequence);
        assert_eq!(actual.schema_version, 1);
        assert_eq!(actual.entry, entry);
    }
    let history: Vec<_> = records
        .into_iter()
        .map(|record| record.entry.event)
        .collect();
    let replayed = Run::replay(&history).unwrap();
    assert_eq!(replayed, live);
    let state = replayed.task(&task).unwrap();
    assert_eq!(state.task().member, successor);
    assert!(state.is_acknowledged() && state.is_closed());
    assert_eq!(state.reports().len(), 1);
}

#[tokio::test]
async fn rejects_replayed_member_attribution_that_contradicts_the_transition() {
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("ledger.db");
    let storage = Storage::connect(&format!("sqlite://{}?mode=rwc", database.display()))
        .await
        .unwrap();
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let run = RunId("run-1".into());
    storage
        .append_run_event(&NewLedgerEvent {
            event_id: "event-1".into(),
            occurred_at: 0,
            source_at: None,
            actor: LedgerActor {
                member: Some(MemberId("member-a".into())),
                ..LedgerActor::default()
            },
            node_id: None,
            command_id: None,
            causation_id: None,
            event: RunEvent {
                run: run.clone(),
                transition: RunTransition::AcknowledgeTask {
                    by: MemberId("member-b".into()),
                    task: TaskId("assignment-1".into()),
                },
            },
        })
        .await
        .unwrap();

    assert_eq!(
        storage.read_run_events(&run).await,
        Err(LedgerError::InvalidEvent)
    );
}

// Version 1 payload compatibility

const V1_PAYLOADS: &str = include_str!("fixtures/ledger-v1.jsonl");

#[tokio::test]
async fn reads_and_writes_frozen_v1_payloads() {
    let directory = tempfile::tempdir().unwrap();
    let url = format!(
        "sqlite://{}?mode=rwc",
        directory.path().join("ledger.db").display()
    );
    let storage = Storage::connect(&url).await.unwrap();
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let mut connection = SqliteConnection::connect(&url).await.unwrap();
    let legacy_run = RunId("legacy".into());
    let new_run = RunId("new".into());
    let event_types = [
        "run_started",
        "member_seated",
        "assignment_issued",
        "assignment_handed_over",
        "assignment_acknowledged",
        "assignment_reported",
        "assignment_reported",
        "assignment_closed",
    ];
    let payloads: Vec<_> = V1_PAYLOADS.lines().collect();
    assert_eq!(event_types.len(), payloads.len());

    // Populate the ledger with bytes captured before the storage codec existed.
    for (index, (kind, payload)) in event_types.iter().zip(&payloads).enumerate() {
        sqlx::query(
            "INSERT INTO azami_ledger_events
             (event_id, run_id, assignment_id, event_type, schema_version, occurred_at, command_id, transition)
             VALUES (?, ?, ?, ?, 1, 0, ?, ?)",
        )
        .bind(format!("legacy-{index}"))
        .bind(&legacy_run.0)
        .bind((index >= 2).then_some("assignment-1"))
        .bind(kind)
        .bind((index < 2).then_some("legacy-command"))
        .bind(payload)
        .execute(&mut connection)
        .await
        .unwrap();
    }

    let events = storage.read_run_events(&legacy_run).await.unwrap();
    assert_eq!(events.len(), payloads.len());
    let RunTransition::Start(start) = &events[0].entry.event.transition else {
        panic!("expected a Run start");
    };
    assert_eq!(start.definition.coordinator.0, "lead");
    assert_eq!(start.definition.task_defaults.touching, ["docs/"]);
    assert_eq!(start.definition_digest, "fixture-digest");
    let RunTransition::IssueTask { task, .. } = &events[2].entry.event.transition else {
        panic!("expected an Assignment");
    };
    assert_eq!(task.member, MemberId("worker-member".into()));
    assert_eq!(task.touching, ["docs/guide.md"]);
    for (index, expected) in [(5, ReportKind::Progress), (6, ReportKind::Result)] {
        let RunTransition::RecordReport { report, .. } = &events[index].entry.event.transition
        else {
            panic!("expected a report");
        };
        assert_eq!(report.kind, expected);
        assert_eq!(report.by, MemberId("successor".into()));
    }

    // The earlier writer stored only a sequence range for this command.
    sqlx::query(
        "INSERT INTO azami_ledger_command_results
         (command_id, run_id, first_sequence, last_sequence) VALUES (?, ?, ?, ?)",
    )
    .bind("legacy-command")
    .bind(&legacy_run.0)
    .bind(events[0].sequence)
    .bind(events[1].sequence)
    .execute(&mut connection)
    .await
    .unwrap();
    let mut retry = [events[0].entry.clone(), events[1].entry.clone()];
    for entry in &mut retry {
        entry.event_id.push_str("-retry");
    }
    let result = storage.append_run_command(&retry).await.unwrap();
    assert_eq!(result.sequences, [events[0].sequence, events[1].sequence]);
    assert_eq!(
        result.projection.occupant(&RoleId("lead".into())),
        Some(&MemberId("lead-member".into()))
    );
    assert_eq!(storage.read_run_events(&legacy_run).await.unwrap(), events);

    let mut rewritten_entries: Vec<_> = events.into_iter().map(|row| row.entry).collect();
    for (index, entry) in rewritten_entries.iter_mut().enumerate() {
        entry.event_id = format!("new-{index}");
        entry.event.run = new_run.clone();
        entry.command_id = (index < 2).then(|| "new-command".into());
    }
    storage
        .append_run_command(&rewritten_entries[..2])
        .await
        .unwrap();
    for entry in &rewritten_entries[2..] {
        storage.append_run_event(entry).await.unwrap();
    }

    let rewritten: Vec<String> = sqlx::query_scalar(
        "SELECT transition FROM azami_ledger_events WHERE run_id = ? ORDER BY sequence",
    )
    .bind(&new_run.0)
    .fetch_all(&mut connection)
    .await
    .unwrap();
    assert_eq!(rewritten, payloads);
}

#[tokio::test]
async fn rebuilds_run_and_assignment_from_reopened_sqlite_ledger() {
    let (_directory, url, storage) = ledger().await;
    let start = start();
    seed_start(&storage, &start).await;
    let mut other = start.clone();
    other.event_id = "other-start".into();
    other.command_id = Some("other-start".into());
    other.event.run = RunId("other-run".into());
    if let RunTransition::StartWithSeating { name, .. } = &mut other.event.transition {
        *name = Some(azami_formation::TeamName::parse("other").unwrap());
    }
    seed_start(&storage, &other).await;
    let task = work("issue", Some("issue"), "fixture-task");
    let mut contradictory = task.clone();
    contradictory.actor.member = Some(MemberId("other-member".into()));
    assert_eq!(
        storage.append_run_command(&[contradictory]).await,
        Err(LedgerError::InvalidEvent)
    );
    let first = storage
        .append_run_command(std::slice::from_ref(&task))
        .await
        .unwrap();
    assert_eq!(
        storage
            .append_run_command(std::slice::from_ref(&task))
            .await,
        Ok(first)
    );
    let task_id = TaskId("fixture-task".into());
    let member = MemberId("lead-member".into());
    let RunTransition::ChangeSeat(azami_formation::SeatingChange::Add { binding, .. }) =
        credential_test_seat("lead-member", "lead")
    else {
        unreachable!();
    };
    let mut report = event(
        "result",
        Some("result"),
        RunTransition::RecordReport {
            task: task_id.clone(),
            report: azami_formation::Report {
                id: azami_formation::ReportId("result".into()),
                kind: azami_formation::ReportKind::Result,
                by: member.clone(),
            },
        },
    );
    report.actor = LedgerActor {
        member: Some(member.clone()),
        role: Some(RoleId("lead".into())),
        session_id: Some(binding.session_id.clone()),
        ..Default::default()
    };
    storage
        .append_member_report_with_notification(&report, &binding, "Verified fixture", None)
        .await
        .map(|(result, _)| result)
        .unwrap();
    let mut close = event(
        "close",
        Some("close"),
        RunTransition::CloseTask {
            by: member,
            task: task_id.clone(),
        },
    );
    close.actor = report.actor.clone();
    let finished = storage
        .append_bound_member_command(&close, &binding)
        .await
        .unwrap();
    let expected = storage.read_run_events(&start.event.run).await.unwrap();
    drop(storage);

    let reopened = Storage::open_ledger(&url, MigrationMode::Explicit)
        .await
        .unwrap();
    let actual = reopened.read_run_events(&start.event.run).await.unwrap();
    assert_eq!(actual, expected);
    assert!(actual[2].sequence > actual[1].sequence + 1);
    assert_eq!(actual[2].entry, task);
    assert_eq!(
        Run::replay(
            &actual
                .into_iter()
                .map(|row| row.entry.event)
                .collect::<Vec<_>>()
        )
        .unwrap(),
        finished.projection
    );
    let state = finished.projection.task(&task_id).unwrap();
    assert!(state.is_closed());
    assert_eq!(state.reports().len(), 1);
}

// Command deduplication

async fn ledger() -> (tempfile::TempDir, String, Storage) {
    let directory = tempfile::Builder::new()
        .prefix("azami-storage-")
        .tempdir()
        .unwrap();
    let url = format!(
        "sqlite://{}?mode=rwc",
        directory.path().join("ledger.db").display()
    );
    let storage = Storage::connect(&url).await.unwrap();
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    (directory, url, storage)
}

fn event(id: &str, command: Option<&str>, transition: RunTransition) -> NewLedgerEvent {
    NewLedgerEvent {
        event_id: id.into(),
        occurred_at: 1,
        source_at: None,
        actor: LedgerActor::default(),
        node_id: None,
        command_id: command.map(str::to_owned),
        causation_id: None,
        event: RunEvent {
            run: RunId("run".into()),
            transition,
        },
    }
}

fn operator() -> azami_formation::SeatingActor {
    azami_formation::SeatingActor::Operator {
        operator_id: "fixture-operator".into(),
    }
}

fn start() -> NewLedgerEvent {
    let RunTransition::Start(start) = credential_test_start() else {
        unreachable!()
    };
    credential_test_event(
        "start",
        RunTransition::StartWithSeating {
            name: Some(azami_formation::TeamName::parse("fixture").unwrap()),
            start,
            operator_id: "fixture-operator".into(),
            communication_tag: None,
            source_run: None,
            seats: 1,
        },
    )
}

async fn seed_start(storage: &Storage, start: &NewLedgerEvent) {
    let mut initial = start.clone();
    initial.event_id.push_str("-seat");
    initial.event.transition = credential_test_seat("lead-member", "lead");
    storage.register_ledger_reader().await.unwrap();
    storage
        .append_seating_with_notice(
            &[start.clone(), initial],
            &operator(),
            None,
            None,
            azami_storage::SeatingAdmission::new(|_| true),
            None,
        )
        .await
        .unwrap();
}

fn work(id: &str, command: Option<&str>, task: &str) -> NewLedgerEvent {
    event(
        id,
        command,
        RunTransition::IssueTask {
            by: MemberId("lead-member".into()),
            task: Task {
                id: TaskId(task.into()),
                member: MemberId("lead-member".into()),
                summary: format!("Check {task}"),
                touching: vec![],
                acceptance: vec!["Return the Result".into()],
            },
        },
    )
}

#[tokio::test]
async fn retry_with_a_new_event_id_returns_the_original_sequence() {
    let (_directory, _url, storage) = ledger().await;
    seed_start(&storage, &start()).await;
    let entry = work("seat", Some("seat-command"), "coordinator");
    let original = storage
        .append_run_command(std::slice::from_ref(&entry))
        .await
        .unwrap();
    let retry = work("retry", Some("seat-command"), "coordinator");
    assert_eq!(
        storage
            .append_run_command(std::slice::from_ref(&retry))
            .await,
        Ok(original)
    );
    let recorded = storage.read_run_events(&entry.event.run).await.unwrap();
    assert_eq!(recorded.len(), 3);
    assert_eq!(recorded[2].entry, entry);
}

#[tokio::test]
async fn batch_retry_after_reopen_returns_the_original_projection() {
    let (_directory, url, storage) = ledger().await;
    seed_start(&storage, &start()).await;
    let batch = [
        work("first", Some("batch"), "first"),
        work("second", Some("batch"), "second"),
    ];
    let original = storage.append_run_command(&batch).await.unwrap();
    assert_eq!(original.sequences, [3, 4]);
    assert!(original.projection.task(&TaskId("second".into())).is_some());
    storage
        .append_run_command(&[work("later", Some("later"), "later")])
        .await
        .unwrap();
    drop(storage);

    let reopened = Storage::connect(&url).await.unwrap();
    let mut retry = batch.clone();
    for entry in &mut retry {
        entry.event_id.push_str("-retry");
        entry.occurred_at += 1;
        entry.actor.session_id = Some("new-session".into());
    }
    assert_eq!(reopened.append_run_command(&retry).await, Ok(original));
    let history = reopened.read_run_events(&batch[0].event.run).await.unwrap();
    assert_eq!(history.len(), 5);
    assert_eq!(history[2].entry, batch[0]);
    assert_eq!(history[3].entry, batch[1]);
}

#[tokio::test]
async fn changed_intent_is_rejected_without_writing() {
    let (_directory, _url, storage) = ledger().await;
    seed_start(&storage, &start()).await;
    let batch = [
        work("first", Some("batch"), "first"),
        work("second", Some("batch"), "second"),
    ];
    storage.append_run_command(&batch).await.unwrap();
    let run = &batch[0].event.run;
    let original = storage.read_run_events(run).await.unwrap();

    let mut changed_actor = batch.clone();
    changed_actor[0].actor.member = Some(MemberId("another-actor".into()));
    let mut changed_run = batch.clone();
    for entry in &mut changed_run {
        entry.event.run = RunId("another-run".into());
    }
    let mut changed_payload = batch.clone();
    changed_payload[0] = work("retry", Some("batch"), "another-member");
    let reordered = [batch[1].clone(), batch[0].clone()];
    for retry in [
        changed_actor.as_slice(),
        changed_run.as_slice(),
        changed_payload.as_slice(),
        reordered.as_slice(),
        &batch[..1],
    ] {
        let error = storage.append_run_command(retry).await.unwrap_err();
        assert_eq!(error, LedgerError::CommandConflict);
        assert_eq!(error.code(), "ledger_command_conflict");
    }
    assert_eq!(storage.read_run_events(run).await.unwrap(), original);
}

#[tokio::test]
async fn invalid_and_partially_written_batches_leave_no_result() {
    let (_directory, _url, storage) = ledger().await;
    let start = start();
    seed_start(&storage, &start).await;
    let mut invalid = work("invalid", Some("batch"), "invalid");
    let RunTransition::IssueTask { task, .. } = &mut invalid.event.transition else {
        unreachable!();
    };
    task.member = MemberId("unknown".into());
    let first = work("first", Some("batch"), "first");
    assert_eq!(
        storage.append_run_command(&[first.clone(), invalid]).await,
        Err(LedgerError::InvalidEvent)
    );

    let mut second = work("start", Some("batch"), "second");
    assert_eq!(
        storage
            .append_run_command(&[first.clone(), second.clone()])
            .await,
        Err(LedgerError::Write)
    );
    assert_eq!(
        storage
            .read_run_events(&start.event.run)
            .await
            .unwrap()
            .len(),
        2
    );

    second.event_id = "second".into();
    let result = storage.append_run_command(&[first, second]).await.unwrap();
    assert_eq!(result.sequences, [3, 4]);
}

#[tokio::test]
async fn concurrent_retries_share_one_result() {
    let (_directory, url, storage) = ledger().await;
    seed_start(&storage, &start()).await;
    let peer = Storage::connect(&url).await.unwrap();
    let original = [work("first", Some("command"), "lead")];
    let retry = [work("second", Some("command"), "lead")];
    let (first, second) = tokio::join!(
        storage.append_run_command(&original),
        peer.append_run_command(&retry),
    );
    assert_eq!(first.unwrap(), second.unwrap());
    assert_eq!(
        storage
            .read_run_events(&original[0].event.run)
            .await
            .unwrap()
            .len(),
        3
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(12))]

    #[test]
    fn repeated_commands_project_the_same_state(retries in 0..=16_usize) {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let (_directory, _url, storage) = ledger().await;
                seed_start(&storage, &start()).await;
                let batch = [work("first", Some("batch"), "first"), work("second", Some("batch"), "second")];
                let original = storage.append_run_command(&batch).await.unwrap();
                for index in 0..retries {
                    let mut attempt = batch.clone();
                    for entry in &mut attempt {
                        entry.event_id = format!("{}-retry-{index}", entry.event_id);
                    }
                    prop_assert_eq!(storage.append_run_command(&attempt).await, Ok(original.clone()));
                }
                let recorded = storage.read_run_events(&batch[0].event.run).await.unwrap();
                let events: Vec<_> = recorded.into_iter().map(|row| row.entry.event).collect();
                prop_assert_eq!(events.len(), batch.len() + 2);
                prop_assert_eq!(Run::replay(&events).unwrap(), original.projection);
                Ok(())
            })?;
    }
}

#[tokio::test]
async fn baseline_commands_reject_missing_ranges_even_for_one_event() {
    let (_directory, url, storage) = ledger().await;
    seed_start(&storage, &start()).await;
    for member in ["original", "later"] {
        storage
            .append_run_command(&[work(member, Some(member), member)])
            .await
            .unwrap();
    }

    // Model Events whose Command ID has no recorded range.
    let mut connection = sqlx::SqliteConnection::connect(&url).await.unwrap();
    sqlx::query("UPDATE azami_ledger_events SET command_id = 'legacy' WHERE event_id = 'original'")
        .execute(&mut connection)
        .await
        .unwrap();
    let retry = [work("retry", Some("legacy"), "original")];
    assert_eq!(
        storage.append_run_command(&retry).await,
        Err(LedgerError::CommandConflict)
    );

    sqlx::query("UPDATE azami_ledger_events SET command_id = 'legacy' WHERE event_id = 'later'")
        .execute(&mut connection)
        .await
        .unwrap();
    assert_eq!(
        storage.append_run_command(&retry).await,
        Err(LedgerError::CommandConflict)
    );
    assert_eq!(
        storage
            .read_run_events(&retry[0].event.run)
            .await
            .unwrap()
            .len(),
        4
    );
}

// Credential rejection

async fn credential_test_ledger() -> (tempfile::TempDir, String, Storage) {
    let directory = tempfile::tempdir().unwrap();
    let url = format!(
        "sqlite://{}?mode=rwc",
        directory.path().join("ledger.db").display()
    );
    let storage = Storage::connect(&url).await.unwrap();
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    seed_start(&storage, &start()).await;
    (directory, url, storage)
}

fn credential_test_event(id: &str, transition: RunTransition) -> NewLedgerEvent {
    NewLedgerEvent {
        event_id: id.into(),
        occurred_at: 0,
        source_at: None,
        actor: LedgerActor::default(),
        node_id: None,
        command_id: Some(id.into()),
        causation_id: None,
        event: RunEvent {
            run: RunId("run".into()),
            transition,
        },
    }
}

fn credential_test_start() -> RunTransition {
    RunTransition::Start(Box::new(RunStart {
        definition: FormationDefinition::from_toml(
            "version = 1\nid = 'team'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n[[roles]]\nid = 'worker'\n",
        )
        .unwrap(),
        definition_digest: "fixture-digest".into(),
        azami_version: "0.0.1".into(),
        policy_version: "1".into(),
        enrolled_create: None,
    }))
}

fn credential_test_seat(member: &str, role: &str) -> RunTransition {
    RunTransition::ChangeSeat(azami_formation::SeatingChange::Add {
        member: MemberId(member.into()),
        role: RoleId(role.into()),
        binding: azami_formation::SeatBinding {
            window_id: None,
            node_id: "fixture-node".into(),
            pane_id: format!("{role}-pane"),
            session_id: format!("{role}-session"),
        },
    })
}

fn issue(summary: &str, acceptance: &str) -> NewLedgerEvent {
    credential_test_event(
        "issue",
        RunTransition::IssueTask {
            by: MemberId("lead-member".into()),
            task: Task {
                id: TaskId("assignment".into()),
                member: MemberId("lead-member".into()),
                summary: summary.into(),
                touching: vec![],
                acceptance: vec![acceptance.into()],
            },
        },
    )
}

fn synthetic_value() -> String {
    (b'A'..=b'Z')
        .rev()
        .chain(b'0'..=b'9')
        .map(char::from)
        .collect()
}

#[tokio::test]
async fn rejects_credentials_in_new_assignment_text() {
    let (_directory, _url, storage) = credential_test_ledger().await;
    let synthetic = synthetic_value();
    let summary = format!("Use API_TOKEN = \"{synthetic}\".");
    let entry = issue(&summary, "The example runs");
    let error = storage
        .append_run_command(std::slice::from_ref(&entry))
        .await
        .unwrap_err();
    assert_eq!(error.code(), "ledger_contains_secret");
    assert!(!error.to_string().contains(&synthetic));

    let mut batch = [
        work("second-task", Some("assign-work"), "second-task"),
        issue(
            "Run the example",
            &format!("Authorization: Bearer {synthetic}"),
        ),
    ];
    for entry in &mut batch {
        entry.command_id = Some("assign-work".into());
    }
    let error = storage.append_run_command(&batch).await.unwrap_err();
    assert_eq!(error.code(), "ledger_contains_secret");
    assert!(!error.to_string().contains(&synthetic));
    assert_eq!(
        storage
            .read_run_events(&entry.event.run)
            .await
            .unwrap()
            .len(),
        2
    );

    batch[1] = issue("Use the configured token", "The example runs");
    batch[1].command_id = Some("assign-work".into());
    let result = storage.append_run_command(&batch).await.unwrap();
    assert_eq!(result.sequences, [3, 4]);
}

#[tokio::test]
async fn rejects_credentials_in_formation_defaults_and_event_metadata() {
    let (_directory, _url, storage) = credential_test_ledger().await;
    let synthetic = synthetic_value();
    let text = format!("API_TOKEN = \"{synthetic}\"");
    let run = RunId("new-run".into());
    let mut entry = credential_test_event("start-with-defaults", credential_test_start());
    entry.event.run = run.clone();
    let RunTransition::Start(mut start) = entry.event.transition else {
        unreachable!();
    };
    start.definition.task_defaults.acceptance = vec![text.clone()];
    entry.event.transition = RunTransition::StartWithSeating {
        start,
        operator_id: "fixture-operator".into(),
        name: Some(azami_formation::TeamName::parse("new-fixture-team").unwrap()),
        communication_tag: None,
        source_run: None,
        seats: 1,
    };

    let mut seat = entry.clone();
    seat.event_id = "new-seat".into();
    seat.event.transition = credential_test_seat("lead-member", "lead");
    let mut batch = [entry, seat];
    let error = storage
        .append_seating_with_notice(
            &batch,
            &operator(),
            None,
            None,
            azami_storage::SeatingAdmission::new(|_| true),
            None,
        )
        .await
        .unwrap_err();
    assert_eq!(error.code(), "ledger_contains_secret");
    assert!(!error.to_string().contains(&synthetic));
    assert!(storage.read_run_events(&run).await.unwrap().is_empty());

    if let RunTransition::StartWithSeating { start, .. } = &mut batch[0].event.transition {
        start.definition.task_defaults.acceptance.clear();
    }
    batch[0].node_id = Some(text);
    assert_eq!(
        storage
            .append_seating_with_notice(
                &batch,
                &operator(),
                None,
                None,
                azami_storage::SeatingAdmission::new(|_| true),
                None
            )
            .await
            .unwrap_err()
            .code(),
        "ledger_contains_secret"
    );
    assert!(storage.read_run_events(&run).await.unwrap().is_empty());

    batch[0].node_id = None;
    let result = storage
        .append_seating_with_notice(
            &batch,
            &operator(),
            None,
            None,
            azami_storage::SeatingAdmission::new(|_| true),
            None,
        )
        .await
        .unwrap();
    assert_eq!(result.sequences, [3, 4]);
}

#[tokio::test]
async fn earlier_assignment_text_replays_without_the_write_check() {
    let (_directory, url, storage) = credential_test_ledger().await;
    let summary = format!("API_TOKEN={}", synthetic_value());
    let expected = issue(&summary, "The example runs").event;
    let payload = serde_json::json!({
        "issue_assignment": {
            "by": "lead-member",
            "assignment": {
                "id": "assignment",
                "member": "lead-member",
                "summary": summary,
                "touching": [],
                "acceptance": ["The example runs"]
            }
        }
    });
    let mut connection = SqliteConnection::connect(&url).await.unwrap();
    sqlx::query(
        "INSERT INTO azami_ledger_events
         (event_id, run_id, assignment_id, event_type, schema_version, occurred_at, transition)
         VALUES ('legacy', 'run', 'assignment', 'assignment_issued', 1, 0, ?)",
    )
    .bind(payload.to_string())
    .execute(&mut connection)
    .await
    .unwrap();
    let events: Vec<_> = storage
        .read_run_events(&expected.run)
        .await
        .unwrap()
        .into_iter()
        .map(|row| row.entry.event)
        .collect();
    assert_eq!(events.last(), Some(&expected));
    let projection = Run::replay(&events).unwrap();
    assert_eq!(
        projection
            .task(&TaskId("assignment".into()))
            .unwrap()
            .task()
            .summary,
        summary
    );
}
