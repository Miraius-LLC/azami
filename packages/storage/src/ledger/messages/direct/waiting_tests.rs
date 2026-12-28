use super::*;
use crate::MigrationMode;
use serde_json::Value;

const FIXTURE: &str = "
    INSERT INTO azami_ledger_events (event_id, run_id, event_type, schema_version, occurred_at, transition)
    VALUES ('waiting-fixture-start', 'run:waiting-fixture', 'run_started', 1, 1, '{}');
    WITH RECURSIVE ordinal(n) AS (
        VALUES (1) UNION ALL SELECT n + 1 FROM ordinal WHERE n < EVENT_COUNT
    )
    INSERT INTO azami_ledger_events (event_id, run_id, event_type, schema_version, occurred_at, transition)
    SELECT 'waiting-fixture-' || n,
           CASE WHEN n <= MESSAGE_COUNT + 2 THEN 'run:waiting-fixture' ELSE 'run:waiting-history-' || (n % 28) END,
           CASE n WHEN MESSAGE_COUNT + 1 THEN 'assignment_reported'
                WHEN MESSAGE_COUNT + 2 THEN 'assignment_issued'
                ELSE 'message_recorded' END,
           1, 10, '{}'
    FROM ordinal ORDER BY n;

    INSERT INTO azami_delivery_seats
        (team_id, member_id, node_id, pane_id, session_id, placement_event_id, window_id)
    VALUES ('run:waiting-fixture', 'first', 'waiting-fixture-node', 'pane-1', 's1', 'placement-1', 'window-1'),
           ('run:waiting-fixture', 'second', 'waiting-fixture-node', 'pane-2', 's2', 'placement-2', 'window-2');
    INSERT INTO azami_ledger_command_results (command_id, run_id, first_sequence, last_sequence)
    SELECT event_id, run_id, sequence, sequence FROM azami_ledger_events
    WHERE run_id = 'run:waiting-fixture' AND event_type = 'message_recorded';
    INSERT INTO azami_messages
        (sequence, command_id, source_team, source_member, recipient_team, recipient_member,
         accepted_ms, expires_ms, schema_version, intent)
    SELECT first_sequence, command_id, run_id, 'sender', run_id,
           CASE WHEN first_sequence % 2 = 0 THEN 'first' ELSE 'second' END, 10, 100, 1, '{}'
    FROM azami_ledger_command_results WHERE run_id = 'run:waiting-fixture';
    INSERT INTO azami_direct_deliveries (delivery_id, kind, team_id, member_id, message_sequence)
    SELECT 'delivery:' || command_id, 'message', recipient_team, recipient_member, sequence
    FROM azami_messages WHERE recipient_team = 'run:waiting-fixture';

    INSERT INTO azami_report_content (event_sequence, body, redaction_state, retention_class)
    SELECT sequence, 'Report body', 'screened', 'report' FROM azami_ledger_events
    WHERE run_id = 'run:waiting-fixture' AND event_type = 'assignment_reported';
    INSERT INTO azami_direct_deliveries (delivery_id, kind, team_id, member_id, event_sequence, notice_body)
    SELECT CASE WHEN event_type = 'assignment_issued' THEN 'non-delivery:task-notice:waiting-fixture'
                ELSE event_id END,
           CASE WHEN event_type = 'assignment_issued' THEN 'non_delivery' ELSE 'report' END,
           run_id, 'first', sequence, 'Notice body'
    FROM azami_ledger_events WHERE run_id = 'run:waiting-fixture'
       AND event_type IN ('assignment_reported', 'assignment_issued');
";

const TASK_NOTICE: &str = "non-delivery:task-notice:waiting-fixture";

macro_rules! bind_waiting {
    ($query:expr, $pane:expr) => {
        $query
            .bind("waiting-fixture-node")
            .bind($pane)
            .bind(20_i64)
            .bind(None::<&str>)
            .bind(0_i64)
            .bind(i32::try_from(NON_DELIVERY_PREFIX.len() + 1).unwrap())
            .bind(CODEX_THREAD_MISSING)
            .bind(crate::ledger::input_expiry::REASON)
            .bind(azami_formation::message::DIRECT_AGENT_UNAVAILABLE)
    };
}

async fn waiting_fixture(storage: &Storage, events: u32, messages: u32) -> LedgerWriteTx {
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let mut tx = storage.begin_ledger_write().await.unwrap();
    let fixture = FIXTURE
        .replace("EVENT_COUNT", &(events - 1).to_string())
        .replace("MESSAGE_COUNT", &messages.to_string());
    execute!(&mut tx, |conn| sqlx::raw_sql(sqlx::AssertSqlSafe(
        fixture.as_str()
    ))
    .execute(conn))
    .unwrap();
    execute!(&mut tx, |conn| sqlx::query(
        "INSERT INTO azami_message_bodies (sequence, body)
         SELECT sequence, $1 FROM azami_messages WHERE recipient_team = 'run:waiting-fixture'"
    )
    .bind(b"Message body".as_slice())
    .execute(conn))
    .unwrap();
    tx
}

async fn waiting_rows(tx: &mut LedgerWriteTx, sql: &str, pane: Option<&str>) -> Vec<WaitingRow> {
    query!(tx, |conn| bind_waiting!(
        sqlx::query_as(sqlx::AssertSqlSafe(sql)),
        pane
    )
    .fetch_all(conn))
    .unwrap()
}

#[tokio::test]
async fn sqlite_waiting_ignores_historical_task_input_expiry_notices() {
    let database = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    waiting_ignores_historical_task_input_expiry_notices(
        Storage::connect(database.url()).await.unwrap(),
        false,
    )
    .await;
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL database"]
async fn postgres_waiting_ignores_historical_task_input_expiry_notices() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    waiting_ignores_historical_task_input_expiry_notices(
        Storage::connect(database.url()).await.unwrap(),
        true,
    )
    .await;
}

async fn waiting_ignores_historical_task_input_expiry_notices(storage: Storage, postgres: bool) {
    const EXPIRED: &str = "non-delivery:delivery:expired-task";
    let mut tx = waiting_fixture(&storage, 7, 4).await;
    execute!(&mut tx, |conn| sqlx::raw_sql(
        "INSERT INTO azami_ledger_events
             (event_id, run_id, event_type, schema_version, occurred_at, causation_id, transition)
         VALUES ('expired-input-unknown:delivery:expired-task', 'run:waiting-fixture',
                 'delivery_input_abandoned', 2, 15, 'delivery-input:delivery:expired-task', '{}');
         INSERT INTO azami_direct_deliveries
             (delivery_id, kind, team_id, member_id, event_sequence, notice_body)
         SELECT 'non-delivery:delivery:expired-task', 'non_delivery', run_id, 'first',
                sequence, 'Input unconfirmed'
         FROM azami_ledger_events
         WHERE event_id = 'expired-input-unknown:delivery:expired-task';"
    )
    .execute(conn))
    .unwrap();

    let rows = waiting_rows(&mut tx, &waiting_statement(postgres), Some("pane-1")).await;
    assert!(rows.iter().any(|row| row.delivery_id == TASK_NOTICE));
    assert!(
        rows.iter().all(|row| row.delivery_id != EXPIRED),
        "the historical Task input expiry notice was selected"
    );
    tx.finish(Ok(())).await.unwrap();
}

#[tokio::test]
async fn sqlite_direct_offer_uses_verified_window_kind() {
    let database = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    direct_offer_uses_verified_window_kind(Storage::connect(database.url()).await.unwrap()).await;
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL database"]
async fn postgres_direct_offer_uses_verified_window_kind() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    direct_offer_uses_verified_window_kind(Storage::connect(database.url()).await.unwrap()).await;
}

async fn direct_offer_uses_verified_window_kind(storage: Storage) {
    let mut tx = waiting_fixture(&storage, 7, 4).await;
    execute!(&mut tx, |conn| sqlx::raw_sql(
        "UPDATE azami_delivery_seats SET window_id = 'tty:adapter-window' WHERE member_id = 'first';
         UPDATE azami_delivery_seats SET window_id = 'opaque-native-window' WHERE member_id = 'second';
         UPDATE azami_messages SET expires_ms = 9223372036854775807;"
    )
    .execute(conn))
    .unwrap();
    tx.finish(Ok(())).await.unwrap();

    let claim = async |delivery, member: &MemberId, window, session, kind| {
        storage
            .claim_direct_offer_with_body(
                delivery,
                "waiting-fixture-node",
                (None, window, session),
                (member, kind),
                "abcdef01",
            )
            .await
            .unwrap()
    };
    let first = MemberId("first".into());
    let second = MemberId("second".into());
    assert!(
        claim(
            "delivery:waiting-fixture-1",
            &first,
            "tty:adapter-window",
            "new-adapter-session",
            DirectWindowKind::Adapter,
        )
        .await
        .is_none()
    );
    assert!(
        claim(
            "delivery:waiting-fixture-1",
            &first,
            "tty:adapter-window",
            "s1",
            DirectWindowKind::Adapter,
        )
        .await
        .is_some()
    );
    assert!(
        claim(
            "delivery:waiting-fixture-2",
            &second,
            "opaque-native-window",
            "different-native-session",
            DirectWindowKind::NativeTerminal,
        )
        .await
        .is_none()
    );
    assert!(
        claim(
            "delivery:waiting-fixture-2",
            &second,
            "opaque-native-window",
            "s2",
            DirectWindowKind::NativeTerminal,
        )
        .await
        .is_some()
    );
}

#[tokio::test]
async fn sqlite_waiting_delivery_keeps_all_columns_in_order() {
    let sqlite_fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    let storage = Storage::connect(sqlite_fixture.url()).await.unwrap();
    compare_waiting_rows(storage, false).await;
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL database"]
async fn postgres_waiting_delivery_keeps_all_columns_in_order() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    let url = database.url();
    let storage = Storage::connect(url).await.unwrap();
    compare_waiting_rows(storage, true).await;
}

async fn compare_waiting_rows(storage: Storage, postgres: bool) {
    let mut tx = waiting_fixture(&storage, 7, 4).await;
    let sql = waiting_statement(postgres);
    let old_sql = sql
        .replace(
            "CASE WHEN d.kind = 'non_delivery' OR e.run_id IS NOT NULL THEN",
            "",
        )
        .replace(") END AS team_start", ") AS team_start");
    assert_ne!(sql, old_sql);

    for (pane, expected_rows) in [(None, 6), (Some("pane-1"), 4)] {
        let rows = waiting_rows(&mut tx, &sql, pane).await;
        let old_rows = waiting_rows(&mut tx, &old_sql, pane).await;
        assert_eq!(rows.len(), expected_rows);
        assert_eq!(rows, old_rows);
        assert_eq!(rows[rows.len() - 2].kind, "report");
        assert_eq!(
            rows[rows.len() - 2].unscoped_report_session.as_deref(),
            Some("s1")
        );
        assert_eq!(rows[rows.len() - 1].delivery_id, TASK_NOTICE);
        let (messages, event_deliveries) = rows.split_at(rows.len() - 2);
        assert!(messages.iter().all(|row| row.expires_ms == Some(100)));
        let event_deadline = 10 + crate::ledger::report_content::REPORT_RETENTION_MS;
        assert!(
            event_deliveries
                .iter()
                .all(|row| row.expires_ms == Some(event_deadline))
        );
        assert!(
            rows[..rows.len() - 2]
                .iter()
                .all(|row| row.team_start.is_none())
        );
        assert!(
            rows[rows.len() - 2..]
                .iter()
                .all(|row| row.team_start.as_deref() == Some("{}"))
        );
    }
    execute!(&mut tx, |conn| sqlx::query(
        "INSERT INTO azami_delivery_seats
         (team_id, member_id, node_id, pane_id, session_id, placement_event_id, window_id)
         VALUES ('run:other-team', 'third', 'waiting-fixture-node', 'pane-1', 's1', 'placement-3', 'window-1')"
    ).execute(conn)).unwrap();
    let rows = waiting_rows(&mut tx, &sql, Some("pane-1")).await;
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[rows.len() - 2].unscoped_report_session, None);
    tx.0.complete(false).await.unwrap();
}

#[tokio::test]
async fn sqlite_waiting_delivery_skips_resolved_message_notices() {
    let sqlite_fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    let storage = Storage::connect(sqlite_fixture.url()).await.unwrap();
    assert_waiting_notices(storage, false).await;
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL database"]
async fn postgres_waiting_delivery_skips_resolved_message_notices() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    let url = database.url();
    let storage = Storage::connect(url).await.unwrap();
    assert_waiting_notices(storage, true).await;
}

async fn seed_waiting_notices(tx: &mut LedgerWriteTx) {
    execute!(tx, |conn| sqlx::raw_sql(
        "UPDATE azami_direct_deliveries SET state = 'handed_off'
         WHERE delivery_id = 'delivery:waiting-fixture-1';
         UPDATE azami_direct_deliveries SET started_ms = 12
         WHERE delivery_id = 'delivery:waiting-fixture-2';
         INSERT INTO azami_direct_deliveries
             (delivery_id, kind, team_id, member_id, message_sequence, notice_body)
         SELECT 'non-delivery:' || delivery_id, 'non_delivery', team_id, 'first',
                message_sequence, 'Message notice'
         FROM azami_direct_deliveries WHERE delivery_id IN (
             'delivery:waiting-fixture-1', 'delivery:waiting-fixture-2',
             'delivery:waiting-fixture-3'
         );"
    )
    .execute(conn))
    .unwrap();
}

async fn assert_waiting_notices(storage: Storage, postgres: bool) {
    let mut tx = waiting_fixture(&storage, 7, 4).await;
    seed_waiting_notices(&mut tx).await;
    let rows = waiting_rows(&mut tx, &waiting_statement(postgres), Some("pane-1")).await;
    let notices: Vec<_> = rows
        .iter()
        .filter(|row| row.kind == "non_delivery")
        .map(|row| row.delivery_id.as_str())
        .collect();
    assert_eq!(
        notices,
        ["non-delivery:delivery:waiting-fixture-3", TASK_NOTICE]
    );
    tx.0.complete(false).await.unwrap();
}

#[tokio::test]
#[ignore = "explicit trial on a dedicated empty PostgreSQL database"]
async fn waiting_delivery_large_postgres_plan() {
    use sqlx::Connection as _;

    let url = crate::test_postgres_url("AZAMI_TEST_POSTGRES_WAITING_SQL_TRIAL_URL").unwrap();
    let mut connection = sqlx::PgConnection::connect(&url).await.unwrap();
    let empty: bool = sqlx::query_scalar(
        "SELECT NOT EXISTS (SELECT 1 FROM information_schema.tables
                            WHERE table_schema NOT IN ('information_schema', 'pg_catalog'))",
    )
    .fetch_one(&mut connection)
    .await
    .unwrap();
    assert!(
        empty,
        "the waiting SQL trial requires an empty database schema"
    );
    connection.close().await.unwrap();

    let storage = Storage::connect(&url).await.unwrap();
    let mut tx = waiting_fixture(&storage, 93_256, 720).await;
    seed_waiting_notices(&mut tx).await;
    let LedgerConnection::Postgres(conn) = tx.connection() else {
        panic!("the waiting SQL trial requires PostgreSQL");
    };
    sqlx::query("ANALYZE azami_ledger_events")
        .execute(&mut *conn)
        .await
        .unwrap();
    let sql = waiting_statement(true);
    let explain = format!("EXPLAIN (ANALYZE, TIMING OFF, FORMAT JSON) {sql}");
    let plan: Value = bind_waiting!(
        sqlx::query_scalar(sqlx::AssertSqlSafe(explain)),
        None::<&str>
    )
    .fetch_one(conn)
    .await
    .unwrap();
    // Only the Report, Task notice, and unresolved Message notice need the
    // first Event. The two resolved notices are present in the waiting index.
    assert_eq!(plan[0]["Plan"]["Actual Rows"].as_f64(), Some(722.0));
    assert_eq!(team_start_loops(&plan[0]["Plan"]), Some(3), "{plan}");
    tx.0.complete(false).await.unwrap();
}

fn team_start_loops(plan: &Value) -> Option<u64> {
    if plan["Alias"] == "first" {
        return plan["Actual Loops"].as_u64();
    }
    plan["Plans"].as_array()?.iter().find_map(team_start_loops)
}
