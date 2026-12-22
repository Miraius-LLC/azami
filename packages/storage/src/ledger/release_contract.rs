//! Frozen v0.0.2 writer output, independent of the current Rust vocabulary.
//! Provenance and reproduction live beside the fixtures.

use super::*;

#[derive(serde::Deserialize)]
struct Sample {
    test: String,
    row: EventRow,
    body: Option<String>,
}

#[tokio::test]
async fn release_002_event_encodings_are_unchanged() {
    let sqlite_fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    let mut covered = std::collections::BTreeSet::new();
    let mut populated = std::collections::BTreeSet::new();
    let mut source_time = false;
    for line in include_str!("../../tests/fixtures/v0.0.2/events.jsonl").lines() {
        let sample: Sample = serde_json::from_str(line).unwrap();
        let expected = &sample.row;
        source_time |= expected.source_at.is_some();
        let payload: serde_json::Value = serde_json::from_str(&expected.transition).unwrap();
        for facts in payload.as_object().unwrap().values() {
            if let Some(fields) = facts.as_object() {
                for (key, value) in fields {
                    if !value.is_null() && value != &serde_json::Value::Bool(false) {
                        populated.insert(key.clone());
                    }
                }
            }
        }
        let kind = expected.event_type.clone();
        let version = expected.schema_version;
        covered.insert((kind.clone(), version));
        let event = sample.row.clone().decode().unwrap();
        if kind == "seating_plan_applied" {
            let digest = event.seating_intent_digest.unwrap_or([1; 32]);
            assert_eq!(
                matches_seating_intent(&event, event.seating_actor.as_ref(), digest),
                Ok(version == 3)
            );
            let foreign = SeatingActor::Operator {
                operator_id: "foreign-operator".into(),
            };
            assert_eq!(
                matches_seating_intent(&event, Some(&foreign), digest),
                Err(LedgerError::CommandConflict)
            );
            if version == 3 {
                let mut changed = digest;
                changed[0] ^= 1;
                assert_eq!(
                    matches_seating_intent(&event, event.seating_actor.as_ref(), changed),
                    Err(LedgerError::CommandConflict)
                );
            }
        }
        let storage = Storage::connect(sqlite_fixture.url()).await.unwrap();
        storage
            .migrate(crate::MigrationMode::Explicit)
            .await
            .unwrap();
        let content = sample
            .body
            .as_deref()
            .map(|body| ReportContent::new(&event.entry, body).unwrap());
        if let Some(content) = &content {
            assert_eq!(Some(content.digest()), event.report_body_digest.as_deref());
        }
        let mut tx = storage.begin_ledger_write().await.unwrap();
        append(
            tx.connection(),
            &event.entry,
            event.seating_actor.as_ref(),
            content.as_ref(),
            event.seating_intent_digest.as_ref(),
        )
        .await
        .unwrap();
        let LedgerConnection::Sqlite(connection) = tx.connection() else {
            unreachable!()
        };
        let mut actual: EventRow = sqlx::query_as(READ_RANGE)
            .bind(&event.entry.event.run.0)
            .bind(i64::MIN)
            .bind(i64::MAX)
            .fetch_one(connection)
            .await
            .unwrap();
        // The fresh database allocates its own sequence; all durable identity,
        // attribution, payload bytes and schema names must match the old row.
        actual.sequence = expected.sequence;
        assert_eq!(&actual, expected, "v0.0.2 source test: {}", sample.test);
        tx.finish(Ok(())).await.unwrap();
    }
    // Gated versions plus baseline kinds: fail when coverage silently shrinks.
    assert_eq!(covered.len(), 31);
    // One row per version misses optional populated fields. Keep those old
    // writer shapes even when the Event kind/version count stays unchanged.
    assert!(source_time);
    for field in [
        "communication_tag",
        "source_run_id",
        "native_session_id",
        "previous_generation",
        "generation",
        "admission_event_id",
        "hook_evidence",
        "after_run_end",
    ] {
        assert!(populated.contains(field), "missing populated {field}");
    }
    for (kind, version) in &covered {
        if !matches!(
            kind.as_str(),
            "run_started"
                | "member_seated"
                | "assignment_issued"
                | "assignment_handed_over"
                | "assignment_acknowledged"
                | "assignment_closed"
        ) && !(kind == "assignment_reported" && *version == 1)
        {
            assert!(
                event_registry::is_gated(kind, *version),
                "{kind} v{version}"
            );
        }
    }
}

#[tokio::test]
async fn release_002_sqlite_ledger_replays_and_retries() {
    let sqlite_fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    let storage = Storage::connect(sqlite_fixture.url()).await.unwrap();
    storage
        .migrate(crate::MigrationMode::Explicit)
        .await
        .unwrap();
    let mut tx = storage.begin_ledger_write().await.unwrap();
    let LedgerConnection::Sqlite(connection) = tx.connection() else {
        unreachable!()
    };
    sqlx::raw_sql(include_str!("../../tests/fixtures/v0.0.2/ledger.sql"))
        .execute(connection)
        .await
        .unwrap();
    let LedgerConnection::Sqlite(connection) = tx.connection() else {
        unreachable!()
    };
    let bodies: Vec<(i64, String)> =
        sqlx::query_as("SELECT event_sequence, body FROM azami_report_content")
            .fetch_all(connection)
            .await
            .unwrap();
    assert_eq!(bodies, vec![(6, "é".repeat(32768))]);
    tx.finish(Ok(())).await.unwrap();
    let run = RunId("run".into());
    let history = storage.read_run_events(&run).await.unwrap();
    assert_eq!(history.len(), 6);
    let events: Vec<_> = history.iter().map(|row| row.entry.event.clone()).collect();
    let projection = Run::replay(&events).unwrap();
    let binding = SeatBinding {
        window_id: None,
        node_id: "node".into(),
        pane_id: "pane-lead".into(),
        session_id: "session-lead".into(),
    };
    let task = &history[3];
    assert_eq!(task.entry.event_id, "assign");
    assert_eq!(task.entry.command_id.as_deref(), Some("assign"));
    let RunTransition::IssueTask { task: work, .. } = &task.entry.event.transition else {
        panic!("fixture must issue work");
    };
    assert_eq!(work.id.0, "assignment");
    let result = storage
        .append_bound_member_command(&task.entry, &binding)
        .await
        .unwrap();
    assert_eq!(result.sequences, vec![task.sequence]);
    // A retry returns the original command snapshot, not the later reports.
    assert_eq!(result.projection, Run::replay(&events[..4]).unwrap());
    let mut conflict = task.entry.clone();
    if let RunTransition::IssueTask { task, .. } = &mut conflict.event.transition {
        task.summary.push_str(" changed");
    } else {
        panic!("fixture must issue work");
    }
    assert_eq!(
        storage
            .append_bound_member_command(&conflict, &binding)
            .await,
        Err(LedgerError::CommandConflict)
    );
    let mut foreign = task.entry.clone();
    foreign.actor.member = Some(MemberId("foreign-member".into()));
    assert_eq!(
        storage
            .append_bound_member_command(&foreign, &binding)
            .await,
        Err(LedgerError::CommandConflict)
    );
    let report = &history[5];
    let body = "é".repeat(32768);
    let worker = SeatBinding {
        window_id: None,
        node_id: "node".into(),
        pane_id: "pane-worker".into(),
        session_id: "session-worker".into(),
    };
    let retried = storage
        .append_bound_member_report(&report.entry, &worker, &body)
        .await
        .unwrap();
    assert_eq!(retried.sequences, vec![report.sequence]);
    assert_eq!(retried.projection, projection);
    assert_eq!(
        storage
            .append_bound_member_report(&report.entry, &worker, "changed")
            .await,
        Err(LedgerError::CommandConflict)
    );
    assert_eq!(storage.read_run_events(&run).await.unwrap(), history);
}
