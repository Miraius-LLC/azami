use azami_formation::{
    DeliveryHookEvidence, DeliveryNativeRoute, DeliveryNonSubmission, DeliveryNonSubmissionReason,
    DeliveryReceiptRecord, DeliveryReceiptSource, DeliveryReceiptStage, FormationDefinition,
    RunStart,
};
use serde_json::json;

use super::*;

#[tokio::test]
async fn sqlite_baseline_event_encodings_preserve_populated_fields() {
    let sqlite_fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    let storage = Storage::open_ledger(sqlite_fixture.url(), crate::MigrationMode::Explicit)
        .await
        .unwrap();
    check_baseline_event_encodings(storage).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_baseline_event_encodings_preserve_populated_fields() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    let base = database.url().to_owned();
    let control = crate::postgres::connect(&base).await.unwrap();
    sqlx::query("CREATE SCHEMA azami_baseline_codec")
        .execute(&control)
        .await
        .unwrap();
    let mut url = url::Url::parse(&base).unwrap();
    url.query_pairs_mut()
        .append_pair("options", "-csearch_path=azami_baseline_codec");
    let storage = Storage::open_ledger(url.as_str(), crate::MigrationMode::Explicit)
        .await
        .unwrap();
    check_baseline_event_encodings(storage).await;
    sqlx::query("DROP SCHEMA azami_baseline_codec CASCADE")
        .execute(&control)
        .await
        .unwrap();
}

async fn check_baseline_event_encodings(storage: Storage) {
    let run = RunId("run:codec".into());
    let delivery = DeliveryId("delivery:codec".into());
    let operator = SeatingActor::Operator {
        operator_id: "codec-operator".into(),
    };
    let evidence = DeliveryHookEvidence {
        session_id: "codec-session".into(),
        token_digest: [24; 32],
    };
    let cases = [
        (
            "run_started_with_name",
            "run_started_with_communication",
            1,
            RunTransition::StartWithSeating {
                start: Box::new(RunStart {
                    definition: FormationDefinition::from_toml(
                        "version = 1\nid = 'codec'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'",
                    )
                    .unwrap(),
                    definition_digest: "codec-digest".into(),
                    azami_version: env!("CARGO_PKG_VERSION").into(),
                    policy_version: "1".into(),
                    enrolled_create: None,
                }),
                operator_id: "codec-operator".into(),
                communication_tag: Some("codec-channel".into()),
                source_run: Some(RunId("run:source".into())),
                seats: 1,
                name: Some(azami_formation::TeamName::parse("codec-team").unwrap()),
            },
            Some(&operator),
            json!({
                "communication_tag": "codec-channel",
                "source_run_id": "run:source",
                "operator_id": "codec-operator",
                "initial_seats": 1,
                "name": "codec-team",
            }),
        ),
        (
            "delivery_session_bound",
            "delivery_session_bound",
            2,
            RunTransition::BindDeliverySession {
                delivery: delivery.clone(),
                evidence: azami_formation::DeliveryBindEvidence::native(
                    evidence.clone(),
                    Some("codec-native-session".into()),
                ),
            },
            None,
            json!({
                "delivery_id": "delivery:codec",
                "evidence": {"session_id": "codec-session", "token_digest": vec![24; 32]},
                "native_session_id": "codec-native-session",
            }),
        ),
        (
            "delivery_session_bound",
            "delivery_session_bound",
            3,
            RunTransition::BindDeliverySession {
                delivery: delivery.clone(),
                evidence: azami_formation::DeliveryBindEvidence::Owned {
                    session_id: "owned:codex:0123456789abcdef0123456789abcdef".into(),
                    revision_digest: [25; 32],
                },
            },
            None,
            json!({
                "delivery_id": "delivery:codec",
                "evidence": {
                    "session_id": "owned:codex:0123456789abcdef0123456789abcdef",
                    "token_digest": vec![25; 32],
                },
            }),
        ),
        (
            "delivery_fenced_offer_reserved",
            "delivery_fenced_offer_reserved",
            2,
            RunTransition::ReserveFencedDeliveryOffer {
                delivery: delivery.clone(),
                generation: "new-generation".into(),
                previous_generation: Some("previous-generation".into()),
            },
            None,
            json!({
                "delivery": "delivery:codec",
                "generation": "new-generation",
                "previous_generation": "previous-generation",
            }),
        ),
        (
            "delivery_input_not_sent",
            "delivery_input_not_sent",
            1,
            RunTransition::ConfirmDeliveryNoInput {
                delivery: delivery.clone(),
                generation: "new-generation".into(),
                admission_event_id: Some("admission:codec".into()),
                details: DeliveryNonSubmission {
                    route: DeliveryNativeRoute::SessionQueue,
                    reason: DeliveryNonSubmissionReason::DeadlineExpired,
                },
            },
            None,
            json!({
                "delivery_id": "delivery:codec",
                "generation": "new-generation",
                "admission_event_id": "admission:codec",
                "details": {"route": "session_queue", "reason": "deadline_expired"},
            }),
        ),
        (
            "delivery_input_not_sent",
            "delivery_input_not_sent",
            3,
            RunTransition::ConfirmDeliveryNoInput {
                delivery: delivery.clone(),
                generation: "new-generation".into(),
                admission_event_id: Some("admission:codec".into()),
                details: DeliveryNonSubmission {
                    route: DeliveryNativeRoute::SessionSocket,
                    reason: DeliveryNonSubmissionReason::NoticeExpired,
                },
            },
            None,
            json!({
                "delivery_id": "delivery:codec",
                "generation": "new-generation",
                "admission_event_id": "admission:codec",
                "details": {"route": "session_socket", "reason": "notice_expired"},
            }),
        ),
        (
            "delivery_receipt_after_end",
            "delivery_receipt_recorded",
            1,
            RunTransition::RecordDeliveryReceipt {
                delivery: delivery.clone(),
                receipt: DeliveryReceiptRecord {
                    event_id: "delivery_receipt_after_end".into(),
                    occurred_at: 10,
                    source_at: Some(9),
                    stage: DeliveryReceiptStage::TurnStarted,
                    source: DeliveryReceiptSource::AgentHook,
                    after_run_end: true,
                },
                owned_evidence: None,
                hook_evidence: Some(evidence),
            },
            None,
            json!({
                "delivery_id": "delivery:codec",
                "hook_evidence": {"session_id": "codec-session", "token_digest": vec![24; 32]},
                "after_run_end": true,
            }),
        ),
        (
            "delivery_deferred",
            "delivery_deferred",
            2,
            RunTransition::DeferDelivery {
                delivery,
                generation: Some("new-generation".into()),
                reason: DeliveryDeferralReason::PayloadTooLarge,
            },
            None,
            json!({
                "delivery": "delivery:codec",
                "generation": "new-generation",
                "reason": "payload_too_large",
            }),
        ),
    ];

    // These cases exercise the codec in isolation. Lifecycle and command
    // admission are verified separately with complete histories.
    for (kind, variant, version, transition, actor, facts) in cases {
        let fixture_id = if matches!(
            &transition,
            RunTransition::BindDeliverySession {
                evidence: azami_formation::DeliveryBindEvidence::Owned { .. },
                ..
            }
        ) {
            format!("{kind}-owned")
        } else if version == 3 && kind == "delivery_input_not_sent" {
            format!("{kind}-expired-notice")
        } else {
            kind.to_owned()
        };
        let entry = NewLedgerEvent {
            event_id: fixture_id.clone(),
            occurred_at: 10,
            source_at: Some(9),
            node_id: Some("codec-node".into()),
            command_id: Some(format!("codec:{fixture_id}")),
            causation_id: Some("codec:cause".into()),
            actor: LedgerActor::default(),
            event: RunEvent {
                run: run.clone(),
                transition,
            },
        };
        let mut tx = storage.begin_ledger_write().await.unwrap();
        let result = append(tx.connection(), &entry, actor, None, None).await;
        let sequence = tx
            .finish(result)
            .await
            .unwrap_or_else(|error| panic!("cannot encode {kind} v{version}: {error}"));
        let row: EventRow = match &storage.pool {
            Pool::Sqlite(pool) => {
                sqlx::query_as(READ_RANGE)
                    .bind(&run.0)
                    .bind(sequence)
                    .bind(sequence)
                    .fetch_one(pool)
                    .await
            }
            Pool::Postgres(pool) => {
                sqlx::query_as(READ_RANGE)
                    .bind(&run.0)
                    .bind(sequence)
                    .bind(sequence)
                    .fetch_one(pool)
                    .await
            }
        }
        .unwrap();
        assert_eq!(row.event_type, kind);
        assert_eq!(row.schema_version, version, "{kind}");
        let payload: serde_json::Value = serde_json::from_str(&row.transition).unwrap();
        for (key, value) in facts.as_object().unwrap() {
            assert_eq!(payload[variant][key], *value, "{kind}: {key}");
        }
        let decoded = row.decode().unwrap();
        assert_eq!(decoded.sequence, sequence);
        assert_eq!(decoded.entry, entry);
        assert_eq!(decoded.seating_actor.as_ref(), actor);
    }
}

#[tokio::test]
async fn sqlite_replays_the_first_deployment_ledger() {
    let directory = tempfile::tempdir_in(
        std::env::var_os("AZAMI_TEST_WORKER_SQLITE_DIR")
            .unwrap_or_else(|| std::env::temp_dir().into_os_string()),
    )
    .unwrap();
    let url = format!(
        "sqlite://{}?mode=rwc",
        directory.path().join("deployment.db").display()
    );
    check_first_deployment_ledger(&url).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_replays_the_first_deployment_ledger() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    let base = database.url().to_owned();
    let control = crate::postgres::connect(&base).await.unwrap();
    sqlx::query("CREATE SCHEMA azami_first_deployment")
        .execute(&control)
        .await
        .unwrap();
    let mut url = url::Url::parse(&base).unwrap();
    url.query_pairs_mut()
        .append_pair("options", "-csearch_path=azami_first_deployment");
    check_first_deployment_ledger(url.as_str()).await;
    sqlx::query("DROP SCHEMA azami_first_deployment CASCADE")
        .execute(&control)
        .await
        .unwrap();
}

async fn check_first_deployment_ledger(url: &str) {
    const CAPTURE: &str = include_str!("../../tests/fixtures/first-deployment-ledger.sql");
    let storage = Storage::open_ledger(url, crate::MigrationMode::Explicit)
        .await
        .unwrap();
    match &storage.pool {
        Pool::Sqlite(pool) => sqlx::raw_sql(CAPTURE).execute(pool).await.map(|_| ()),
        Pool::Postgres(pool) => sqlx::raw_sql(CAPTURE).execute(pool).await.map(|_| ()),
    }
    .unwrap();
    let run = RunId("run:deployment-fixture".into());
    let before = storage.read_run_events(&run).await.unwrap();
    drop(storage);
    let reopened = Storage::open_ledger(
        url,
        crate::MigrationMode::Startup {
            budget: crate::MIGRATION_STARTUP_BUDGET,
        },
    )
    .await
    .unwrap();
    // The first deployment can persist this pair without writing any such Event.
    const FIRST_READER_GATE: &str = "INSERT INTO azami_ledger_active_events
        (event_type, schema_version) VALUES ('run_started_with_communication', 1)";
    match &reopened.pool {
        Pool::Sqlite(pool) => sqlx::query(FIRST_READER_GATE)
            .execute(pool)
            .await
            .map(|_| ()),
        Pool::Postgres(pool) => sqlx::query(FIRST_READER_GATE)
            .execute(pool)
            .await
            .map(|_| ()),
    }
    .unwrap();
    let _reader = reopened.register_ledger_reader().await.unwrap();
    let history = reopened.read_run_events(&run).await.unwrap();
    assert_eq!(history, before);
    assert_eq!(
        history
            .iter()
            .map(|row| row.schema_version)
            .collect::<Vec<_>>(),
        [1, 1, 1, 1, 1, 1, 1, 3, 1, 1, 2]
    );
    assert_eq!(history[7].seating_intent_digest, Some([2; 32]));
    assert!(matches!(
        &history[9].entry.event.transition,
        RunTransition::SeatingHandover { by: Some(member), .. } if member.0 == "lead-member"
    ));
    let events = history
        .iter()
        .map(|row| row.entry.event.clone())
        .collect::<Vec<_>>();
    let projection = Run::replay(&events).unwrap();
    assert_eq!(projection.name().unwrap().as_str(), "deployment-fixture");
    assert!(
        projection
            .effective_roles()
            .any(|role| role.id.0 == "review")
    );
    let task = projection.task(&TaskId("task:deployment".into())).unwrap();
    assert_eq!(task.task().member.0, "successor");
    assert_eq!(task.reports()[0].id.0, "report:deployment");
    let report = history.last().unwrap();
    let sequences = [report.sequence];
    let mut tx = reopened.begin_ledger_read().await.unwrap();
    let retained = report_content::read_bodies(
        tx.connection(),
        &run,
        &sequences,
        report.entry.occurred_at - 1,
    )
    .await
    .unwrap();
    assert_eq!(retained[&report.sequence], "Verified deployment");
    let expired =
        report_content::read_bodies(tx.connection(), &run, &sequences, report.entry.occurred_at)
            .await
            .unwrap();
    assert!(expired.is_empty());
    tx.finish(Ok(())).await.unwrap();

    let ranges = "SELECT command_id, first_sequence, last_sequence FROM azami_ledger_command_results ORDER BY first_sequence";
    let actual: Vec<(String, i64, i64)> = match &reopened.pool {
        Pool::Sqlite(pool) => sqlx::query_as(ranges).fetch_all(pool).await,
        Pool::Postgres(pool) => sqlx::query_as(ranges).fetch_all(pool).await,
    }
    .unwrap();
    assert_eq!(
        actual,
        [
            ("start", 1, 3),
            ("issue", 4, 4),
            ("add-role", 5, 7),
            ("transfer", 8, 10),
            ("report", 11, 11)
        ]
        .map(|(id, first, last)| (id.to_owned(), first, last))
    );
    check_refused_records_preserve_rows(&reopened).await;
}

async fn check_refused_records_preserve_rows(storage: &Storage) {
    const V1: &str = include_str!("../../tests/fixtures/ledger-v1.jsonl");
    let start: serde_json::Value = serde_json::from_str(V1.lines().next().unwrap()).unwrap();
    let unnamed = json!({
        "run_started_with_communication": {
            "start": start["start"],
            "operator_id": "fixture",
            "communication_tag": null,
            "source_run_id": null,
            "initial_seats": 0
        }
    })
    .to_string();
    // The reader still accepts run_started, member_seated, assignment_handed_over,
    // assignment_acknowledged, and v1 assignment_reported. Their retirement is deferred.
    const KIND: &str = "run_started_with_communication";
    const INSERT: &str = "INSERT INTO azami_ledger_events
             (sequence, event_id, run_id, event_type, schema_version, occurred_at, transition)
             VALUES (100, $1, $1, $1, 1, 0, $2)";
    macro_rules! insert {
        ($pool:expr) => {
            sqlx::query(INSERT)
                .bind(KIND)
                .bind(&unnamed)
                .execute($pool)
                .await
                .map(|_| ())
        };
    }
    match &storage.pool {
        Pool::Sqlite(pool) => insert!(pool),
        Pool::Postgres(pool) => insert!(pool),
    }
    .unwrap();

    // Reuse the first writer's supported Task facts and its valid envelope.
    // Only the attribution differs. This must fail independently of L2.
    const BAD_ACTOR: &str = "UPDATE azami_ledger_events
        SET actor_member_id = 'different-member' WHERE event_id = 'issue:0'";
    match &storage.pool {
        Pool::Sqlite(pool) => sqlx::query(BAD_ACTOR).execute(pool).await.map(|_| ()),
        Pool::Postgres(pool) => sqlx::query(BAD_ACTOR).execute(pool).await.map(|_| ()),
    }
    .unwrap();
    let before = snapshot_rows(storage).await;
    assert_eq!(
        storage.read_run_events(&RunId(KIND.into())).await,
        Err(LedgerError::InvalidEvent),
    );
    assert_eq!(snapshot_rows(storage).await, before);
    assert_eq!(
        storage
            .read_run_events(&RunId("run:deployment-fixture".into()))
            .await,
        Err(LedgerError::InvalidEvent)
    );
    assert_eq!(snapshot_rows(storage).await, before);
}

#[derive(Debug, PartialEq)]
struct SavedRows {
    events: Vec<EventRow>,
    ranges: Vec<(String, String, i64, i64)>,
    reports: Vec<(i64, String, String, String)>,
}

async fn snapshot_rows(storage: &Storage) -> SavedRows {
    const RANGES: &str = "SELECT command_id, run_id, first_sequence, last_sequence
            FROM azami_ledger_command_results ORDER BY command_id";
    const REPORTS: &str = "SELECT event_sequence, body, redaction_state, retention_class
            FROM azami_report_content ORDER BY event_sequence";
    macro_rules! read {
        ($pool:expr) => {
            SavedRows {
                events: sqlx::query_as(READ_DISCOVERY_HISTORIES)
                    .bind(Option::<&str>::None)
                    .bind(Option::<&str>::None)
                    .bind(false)
                    .fetch_all($pool)
                    .await
                    .unwrap(),
                ranges: sqlx::query_as(RANGES).fetch_all($pool).await.unwrap(),
                reports: sqlx::query_as(REPORTS).fetch_all($pool).await.unwrap(),
            }
        };
    }
    match &storage.pool {
        Pool::Sqlite(pool) => read!(pool),
        Pool::Postgres(pool) => read!(pool),
    }
}
