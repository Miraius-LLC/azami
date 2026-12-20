use super::*;
use crate::MigrationMode;
use serde_json::Value;

const FIXTURE: &str = "
    INSERT INTO azami_ledger_events (event_id, run_id, event_type, schema_version, occurred_at, transition)
    VALUES ('waiting-fixture-start', 'run:waiting-fixture', 'run_started', 1, 1, '{}');
    WITH RECURSIVE ordinal(n) AS (
        VALUES (1) UNION ALL SELECT n + 1 FROM ordinal WHERE n < 93255
    )
    INSERT INTO azami_ledger_events (event_id, run_id, event_type, schema_version, occurred_at, transition)
    SELECT 'waiting-fixture-' || n,
           CASE WHEN n <= 722 THEN 'run:waiting-fixture' ELSE 'run:waiting-history-' || (n % 28) END,
           CASE n WHEN 721 THEN 'assignment_reported' WHEN 722 THEN 'assignment_issued'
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
    WHERE event_id = 'waiting-fixture-721';
    INSERT INTO azami_direct_deliveries (delivery_id, kind, team_id, member_id, event_sequence, notice_body)
    SELECT event_id, CASE WHEN event_type = 'assignment_issued' THEN 'non_delivery' ELSE 'report' END,
           run_id, 'first', sequence, 'Notice body'
    FROM azami_ledger_events WHERE event_id IN ('waiting-fixture-721', 'waiting-fixture-722');
";

#[tokio::test]
async fn sqlite_waiting_delivery_keeps_all_columns_in_order() {
    let storage = Storage::connect("sqlite://:memory:").await.unwrap();
    waiting_delivery_team_start(storage, false).await;
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL database"]
async fn postgres_waiting_delivery_only_looks_up_reports_and_notices() {
    let url = crate::test_postgres_url("AZAMI_TEST_POSTGRES_URL").unwrap();
    let storage = Storage::connect(&url).await.unwrap();
    waiting_delivery_team_start(storage, true).await;
}

async fn waiting_delivery_team_start(storage: Storage, postgres: bool) {
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let mut tx = storage.begin_ledger_write().await.unwrap();
    execute!(&mut tx, |conn| sqlx::raw_sql(FIXTURE).execute(conn)).unwrap();
    execute!(&mut tx, |conn| sqlx::query(
        "INSERT INTO azami_message_bodies (sequence, body)
         SELECT sequence, $1 FROM azami_messages WHERE recipient_team = 'run:waiting-fixture'"
    )
    .bind(b"Message body".as_slice())
    .execute(conn))
    .unwrap();
    execute!(&mut tx, |conn| sqlx::query("ANALYZE azami_ledger_events")
        .execute(conn))
    .unwrap();

    let sql = waiting_statement(postgres);
    let old_sql = sql
        .replace(
            "CASE WHEN d.kind = 'non_delivery' OR e.run_id IS NOT NULL THEN",
            "",
        )
        .replace(") END AS team_start", ") AS team_start");

    macro_rules! bind_waiting {
        ($query:expr, $pane:expr) => {
            $query
                .bind("waiting-fixture-node")
                .bind($pane)
                .bind(20_i64)
                .bind(None::<&str>)
                .bind(0_i64)
                .bind(14_i32)
                .bind(CODEX_THREAD_MISSING)
        };
    }

    if let LedgerConnection::Postgres(conn) = tx.connection() {
        let explain = format!("EXPLAIN (ANALYZE, TIMING OFF, FORMAT JSON) {sql}");
        let plan: Value = bind_waiting!(
            sqlx::query_scalar(sqlx::AssertSqlSafe(explain)),
            None::<&str>
        )
        .fetch_one(conn)
        .await
        .unwrap();
        // Only the Report and the non-delivery notice need the Team's first event.
        assert_eq!(team_start_loops(&plan[0]["Plan"]), Some(2), "{plan}");
    }

    for (pane, expected_rows) in [(None, 722), (Some("pane-1"), 362)] {
        let rows: Vec<WaitingRow> = query!(&mut tx, |conn| bind_waiting!(
            sqlx::query_as(sqlx::AssertSqlSafe(sql.as_str())),
            pane
        )
        .fetch_all(conn))
        .unwrap();
        let old_rows: Vec<WaitingRow> = query!(&mut tx, |conn| bind_waiting!(
            sqlx::query_as(sqlx::AssertSqlSafe(old_sql.as_str())),
            pane
        )
        .fetch_all(conn))
        .unwrap();
        assert_eq!(rows.len(), expected_rows);
        assert_eq!(rows, old_rows);
        assert_eq!(rows[rows.len() - 2].kind, "report");
        assert_eq!(rows[rows.len() - 1].kind, "non_delivery");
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

    tx.0.complete(false).await.unwrap();
}

fn team_start_loops(plan: &Value) -> Option<u64> {
    if plan["Alias"] == "first" {
        return plan["Actual Loops"].as_u64();
    }
    plan["Plans"].as_array()?.iter().find_map(team_start_loops)
}
