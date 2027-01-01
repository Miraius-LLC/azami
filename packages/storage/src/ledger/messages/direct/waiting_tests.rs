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
            .bind(reason::CODEX_THREAD_MISSING)
            .bind(reason::INPUT_UNCONFIRMED)
            .bind(reason::AGENT_UNAVAILABLE)
            .bind(reason::RECEIVER_BUSY)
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
                false,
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
async fn sqlite_reconciling_message_never_claims_new_input() {
    let database = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    reconciling_message_never_claims_new_input(Storage::connect(database.url()).await.unwrap())
        .await;
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL database"]
async fn postgres_reconciling_message_never_claims_new_input() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    reconciling_message_never_claims_new_input(Storage::connect(database.url()).await.unwrap())
        .await;
}

async fn reconciling_message_never_claims_new_input(storage: Storage) {
    let mut tx = waiting_fixture(&storage, 7, 4).await;
    execute!(&mut tx, |conn| sqlx::query(
        "UPDATE azami_messages SET expires_ms = 9223372036854775807"
    )
    .execute(conn))
    .unwrap();
    tx.finish(Ok(())).await.unwrap();

    let member = MemberId("first".into());
    let delivery = "delivery:waiting-fixture-1";
    let node = "waiting-fixture-node";
    let claim = async |reconciliation_only| {
        storage
            .claim_direct_offer_with_body(
                delivery,
                node,
                (None, "window-1", "s1"),
                (&member, DirectWindowKind::Adapter),
                "abcdef01",
                reconciliation_only,
            )
            .await
            .unwrap()
    };
    assert!(claim(true).await.is_none());
    let (reference, retry, _, placement) = claim(false).await.unwrap();
    assert!(!retry);
    storage
        .record_unsent_direct_claim((delivery, &reference), (node, "window-1", "s1", &placement))
        .await
        .unwrap();
    assert!(claim(true).await.is_none());
    assert!(!claim(false).await.unwrap().1);
    let (same_reference, retry, _, _) = claim(true).await.unwrap();
    assert!(retry);
    assert_eq!(same_reference, reference);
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
async fn sqlite_waiting_notices_have_an_eligible_claim_or_leave_the_scan() {
    let database = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    waiting_notices_have_an_eligible_claim_or_leave_the_scan(database.url()).await;
    database.close().unwrap();
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL database"]
async fn postgres_waiting_notices_have_an_eligible_claim_or_leave_the_scan() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    waiting_notices_have_an_eligible_claim_or_leave_the_scan(database.url()).await;
}

const NOTICE_NODE: &str = "waiting-fixture-node";
const NOTICE_ORIGIN: &str = "fixture-origin";
const NOTICE_CREDENTIAL: [u8; 32] = [17; 32];

async fn seed_claim_notices(storage: &Storage) {
    let mut tx = waiting_fixture(storage, 11, 8).await;
    let now = database_time_ms(&mut tx).await.unwrap();
    execute!(&mut tx, |conn| sqlx::query(
        "UPDATE azami_messages SET accepted_ms = $1, expires_ms =
             CASE WHEN command_id IN ('waiting-fixture-1', 'waiting-fixture-2', 'waiting-fixture-7', 'waiting-fixture-8')
                  THEN $2 ELSE $3 END"
    )
    .bind(now - 120_000)
    .bind(now + 600_000)
    .bind(now - 60_000)
    .execute(conn))
    .unwrap();
    execute!(&mut tx, |conn| sqlx::query(
        "UPDATE azami_direct_deliveries SET offer_route = 'legacy'
         WHERE delivery_id IN ('delivery:waiting-fixture-3', 'delivery:waiting-fixture-4',
                               'delivery:waiting-fixture-5')"
    )
    .execute(conn))
    .unwrap();
    execute!(&mut tx, |conn| sqlx::query(
        "UPDATE azami_messages SET source_member = 'first'
         WHERE command_id = 'waiting-fixture-3'"
    )
    .execute(conn))
    .unwrap();
    execute!(&mut tx, |conn| sqlx::query(
        "INSERT INTO azami_message_notices
            (command_id, delivery_id, team_id, member_id, node_id, deadline_ms, state)
         SELECT m.command_id, d.delivery_id, d.team_id, d.member_id, $1, $2, 'admitted'
         FROM azami_direct_deliveries d JOIN azami_messages m ON m.sequence = d.message_sequence
         WHERE d.delivery_id = 'delivery:waiting-fixture-3'"
    )
    .bind(NOTICE_NODE)
    .bind(now - 1)
    .execute(conn))
    .unwrap();
    assert!(
        record_expired_message_input(&mut tx, &DeliveryId("delivery:waiting-fixture-3".into()))
            .await
            .unwrap()
            .is_some()
    );
    execute!(&mut tx, |conn| sqlx::query(
        "UPDATE azami_direct_deliveries SET reason = $1
         WHERE delivery_id = 'delivery:waiting-fixture-5'"
    )
    .bind(reason::CODEX_THREAD_MISSING)
    .execute(conn))
    .unwrap();
    execute!(&mut tx, |conn| sqlx::query(
        "INSERT INTO azami_direct_deliveries
            (delivery_id, kind, team_id, member_id, message_sequence, notice_body)
         SELECT 'non-delivery:' || delivery_id, 'non_delivery', team_id, 'first',
                message_sequence, 'Message notice'
         FROM azami_direct_deliveries WHERE delivery_id IN ('delivery:waiting-fixture-4',
                                   'delivery:waiting-fixture-5', 'delivery:waiting-fixture-6')"
    )
    .execute(conn))
    .unwrap();
    execute!(&mut tx, |conn| sqlx::query(
        "INSERT INTO azami_direct_deliveries
            (delivery_id, kind, team_id, member_id, message_sequence, offer_route, outcome_ms)
         SELECT 'start-unconfirmed:delivery:message:' || m.command_id, 'non_delivery',
                d.team_id, CASE WHEN m.command_id IN ('waiting-fixture-2', 'waiting-fixture-8') THEN 'second' ELSE 'first' END,
                d.message_sequence, CASE WHEN m.command_id = 'waiting-fixture-7' THEN 'socket_start_pending' END, $1
         FROM azami_direct_deliveries d JOIN azami_messages m ON d.message_sequence = m.sequence
         WHERE m.command_id IN ('waiting-fixture-1', 'waiting-fixture-2', 'waiting-fixture-7', 'waiting-fixture-8')"
    ).bind(now).execute(conn)).unwrap();
    execute!(&mut tx, |conn| sqlx::query(
        "UPDATE azami_ledger_events SET occurred_at = $1 WHERE event_id = 'waiting-fixture-9'"
    )
    .bind(now - crate::ledger::report_content::REPORT_RETENTION_MS - 60_000)
    .execute(conn))
    .unwrap();
    execute!(&mut tx, |conn| sqlx::query(
        "INSERT INTO azami_direct_deliveries
            (delivery_id, kind, team_id, member_id, event_sequence, notice_body)
         SELECT 'non-delivery:' || delivery_id, 'non_delivery', team_id, 'first',
                event_sequence, 'Report notice'
         FROM azami_direct_deliveries WHERE delivery_id = 'waiting-fixture-9'"
    )
    .execute(conn))
    .unwrap();
    tx.finish(Ok(())).await.unwrap();

    let socket = "start-unconfirmed:delivery:message:waiting-fixture-1";
    assert_eq!(
        storage
            .claim_direct_offer(
                socket,
                NOTICE_NODE,
                "window-1",
                "s1",
                &MemberId("first".into()),
                "old-socket-reference"
            )
            .await
            .unwrap(),
        Some(("old-socket-reference".into(), false))
    );
    assert!(
        storage
            .claim_direct_offer(
                "start-unconfirmed:delivery:message:waiting-fixture-8",
                NOTICE_NODE,
                "window-2",
                "s2",
                &MemberId("second".into()),
                "old-window-reference"
            )
            .await
            .unwrap()
            .is_some_and(|(_, retry)| !retry)
    );
    let mut tx = storage.begin_ledger_write().await.unwrap();
    // The projected seat moves while the old socket notice is still unconfirmed.
    execute!(&mut tx, |conn| sqlx::raw_sql(
        "UPDATE azami_delivery_seats SET session_id = 'moved-session',
                 placement_event_id = 'moved-placement' WHERE member_id = 'first';
         UPDATE azami_delivery_seats SET window_id = 'window-1' WHERE member_id = 'first';
         UPDATE azami_delivery_seats SET placement_event_id = 'moved-window-placement' WHERE member_id = 'second';
         UPDATE azami_delivery_seats SET window_id = 'moved-window' WHERE member_id = 'second';"
    )
    .execute(conn))
    .unwrap();
    tx.finish(Ok(())).await.unwrap();
}

async fn seed_task_claim_notices(storage: &Storage) {
    use crate::ledger::{delivery_scan_tests::append_events, member_discovery_tests::seed};

    let team = RunId("run:task-notices".into());
    let member = MemberId("member".into());
    let binding = SeatBinding {
        node_id: NOTICE_NODE.into(),
        pane_id: "task-pane".into(),
        session_id: "task-session".into(),
        window_id: Some("task-window".into()),
    };
    seed(storage, &team.0, &binding, false).await;
    storage
        .remember_direct_window(NOTICE_NODE, "task-pane", "task-session", "task-window")
        .await
        .unwrap();
    let mut history = Vec::new();
    for name in ["failure", "socket", "closed"] {
        let task = azami_formation::TaskId(format!("task:{name}"));
        history.extend([
            (
                format!("task-notice-issue-{name}"),
                RunTransition::IssueTask {
                    by: member.clone(),
                    task: azami_formation::Task {
                        id: task.clone(),
                        member: member.clone(),
                        summary: "Complete the fixture Task".into(),
                        touching: vec![],
                        acceptance: vec!["Finish the Task".into()],
                    },
                },
            ),
            (
                format!("delivery:{name}"),
                RunTransition::RegisterDelivery {
                    delivery: DeliveryId(format!("delivery:{name}")),
                    task: task.clone(),
                    destination: binding.clone(),
                },
            ),
        ]);
        if name == "failure" {
            history.push((
                "task-notice-defer".into(),
                RunTransition::DeferDelivery {
                    delivery: DeliveryId("delivery:failure".into()),
                    generation: None,
                    reason: DeliveryDeferralReason::BindingChanged,
                },
            ));
        }
        if name == "closed" {
            history.push((
                "task-notice-cancel".into(),
                RunTransition::CancelTask {
                    task,
                    reason: "Fixture cancellation".into(),
                },
            ));
        }
    }
    append_events(storage, &team.0, &binding, history).await;
    let mut tx = storage.begin_ledger_write().await.unwrap();
    let now = database_time_ms(&mut tx).await.unwrap();
    execute!(&mut tx, |conn| sqlx::query(
        "UPDATE azami_ledger_events SET occurred_at = $1
         WHERE run_id = $2 AND event_type = 'assignment_issued'"
    )
    .bind(now)
    .bind(&team.0)
    .execute(conn))
    .unwrap();
    let history = tx.0.team_history(&team).await.unwrap().unwrap();
    let run = history.projection().unwrap();
    assert!(
        register_task_failure(&mut tx, run, &DeliveryId("delivery:failure".into()), false)
            .await
            .unwrap()
            .is_some()
    );
    for name in ["socket", "closed"] {
        socket_start::remember(
            &mut tx,
            &format!("delivery:{name}"),
            NOTICE_NODE,
            "process",
            Some((&team.0, &format!("task:{name}"), &member.0)),
        )
        .await
        .unwrap();
    }
    tx.finish(Ok(())).await.unwrap();
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NoticePass {
    Excluded,
    Fresh,
    Reconcile,
    Unclaimed,
}

async fn waiting_notices_have_an_eligible_claim_or_leave_the_scan(url: &str) {
    use NoticePass::{Excluded, Fresh, Reconcile, Unclaimed};
    let storage = Storage::connect(url).await.unwrap();
    seed_claim_notices(&storage).await;
    seed_task_claim_notices(&storage).await;
    crate::test_fixtures::seed_enrolled_worker(
        &storage,
        NOTICE_NODE,
        NOTICE_ORIGIN,
        &NOTICE_CREDENTIAL,
    )
    .await
    .unwrap();
    for name in ["socket", "closed"] {
        storage
            .confirm_socket_exit(
                &format!("delivery:{name}"),
                NOTICE_NODE,
                "process",
                (NOTICE_ORIGIN, &NOTICE_CREDENTIAL),
                |_| {},
            )
            .await
            .unwrap();
    }
    let cases = [
        (
            "Task failure notice",
            "non-delivery:task-notice:task:failure",
            [Fresh, Reconcile],
        ),
        (
            "current Task socket notice",
            "start-unconfirmed:delivery:socket",
            [Fresh, Reconcile],
        ),
        (
            "closed Task socket notice",
            "start-unconfirmed:delivery:closed",
            [Unclaimed, Excluded],
        ),
        (
            "claimed socket notice after a session change",
            "start-unconfirmed:delivery:message:waiting-fixture-1",
            [Excluded, Excluded],
        ),
        (
            "current socket notice",
            "start-unconfirmed:delivery:message:waiting-fixture-2",
            [Fresh, Reconcile],
        ),
        (
            "claimed socket notice after a window change",
            "start-unconfirmed:delivery:message:waiting-fixture-8",
            [Excluded, Excluded],
        ),
        (
            "unconfirmed process exit",
            "start-unconfirmed:delivery:message:waiting-fixture-7",
            [Excluded, Excluded],
        ),
        (
            "expired legacy input notice",
            "non-delivery:delivery:waiting-fixture-3",
            [Fresh, Excluded],
        ),
        (
            "ordinary expired legacy notice",
            "non-delivery:delivery:waiting-fixture-4",
            [Excluded, Excluded],
        ),
        (
            "expired legacy Codex notice",
            "non-delivery:delivery:waiting-fixture-5",
            [Fresh, Reconcile],
        ),
        (
            "expired direct Message notice",
            "non-delivery:delivery:waiting-fixture-6",
            [Fresh, Reconcile],
        ),
        (
            "retained Report notice",
            "non-delivery:waiting-fixture-9",
            [Fresh, Reconcile],
        ),
    ];
    let mut observed = [cases.map(|_| Excluded); 2];
    let mut first_refs = HashMap::new();
    let mut offered = Vec::new();
    for (pass, pass_outcomes) in observed.iter_mut().enumerate() {
        let rows = storage
            .waiting_direct_messages(NOTICE_NODE, None)
            .await
            .unwrap();
        for (index, (_, id, _)) in cases.iter().enumerate() {
            let Some(row) = rows.iter().find(|row| row.delivery_id == *id) else {
                continue;
            };
            let (window, session) = match row.recipient.member.0.as_str() {
                "first" => ("window-1", "moved-session"),
                "second" => ("moved-window", "s2"),
                "member" => ("task-window", "task-session"),
                member => panic!("unexpected notice recipient {member}"),
            };
            let reference = format!("notice-{index}-{pass}");
            let claim = storage
                .claim_direct_offer(
                    id,
                    NOTICE_NODE,
                    window,
                    session,
                    &row.recipient.member,
                    &reference,
                )
                .await
                .unwrap();
            pass_outcomes[index] = match claim {
                None => {
                    assert!(
                        storage
                            .record_direct_unavailable(
                                id,
                                NOTICE_NODE,
                                &row.pane_id,
                                window,
                                (true, || None),
                                "No current offer"
                            )
                            .await
                            .unwrap()
                            .is_none()
                    );
                    Unclaimed
                }
                Some((value, false)) => {
                    assert!(first_refs.insert(*id, value).is_none());
                    offered.push((*id, window, row.placement_event_id.clone()));
                    Fresh
                }
                Some((value, true)) => {
                    assert_eq!(first_refs[id], value);
                    Reconcile
                }
            };
        }
    }
    let mut mismatches = Vec::new();
    for (index, (label, _, expected)) in cases.into_iter().enumerate() {
        let actual = observed.each_ref().map(|pass| pass[index]);
        println!("{label}: {actual:?}");
        if expected != actual {
            mismatches.push((label, expected, actual));
        }
    }
    assert!(mismatches.is_empty(), "{mismatches:?}");

    assert!(
        storage
            .claim_direct_offer(
                "non-delivery:delivery:waiting-fixture-3",
                NOTICE_NODE,
                "window-1",
                "moved-session",
                &MemberId("first".into()),
                "stale-expired-notice",
            )
            .await
            .unwrap()
            .is_none(),
        "a stale selection must not claim the notice a second time"
    );

    for (id, window, placement) in &offered {
        assert!(
            storage
                .record_direct_message_outcome(
                    id,
                    NOTICE_NODE,
                    (window, Some(placement)),
                    (NOTICE_ORIGIN, &NOTICE_CREDENTIAL),
                    DirectMessageOutcome::HandedOff
                )
                .await
                .unwrap()
                .0
        );
    }
    let rows = storage
        .waiting_direct_messages(NOTICE_NODE, None)
        .await
        .unwrap();
    assert!(
        rows.iter()
            .all(|row| !offered.iter().any(|(id, _, _)| row.delivery_id == *id))
    );
    assert!(
        rows.iter()
            .all(|row| row.delivery_id != "delivery:waiting-fixture-3")
    );
    crate::test_fixtures::close_pool(&storage).await;
}

#[tokio::test]
async fn sqlite_a_moved_seat_cannot_claim_the_same_body_again() {
    let database = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    a_moved_seat_cannot_claim_the_same_body_again(database.url()).await;
    database.close().unwrap();
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL database"]
async fn postgres_a_moved_seat_cannot_claim_the_same_body_again() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    a_moved_seat_cannot_claim_the_same_body_again(database.url()).await;
}

/// The new Node can dispatch before the old Node withdraws its offer. The claim
/// alone must keep a Message, a Report, and a Task notice in one window.
async fn a_moved_seat_cannot_claim_the_same_body_again(url: &str) {
    let storage = Storage::connect(url).await.unwrap();
    let mut tx = waiting_fixture(&storage, 7, 4).await;
    let now = database_time_ms(&mut tx).await.unwrap();
    execute!(&mut tx, |conn| sqlx::query(
        "UPDATE azami_messages SET accepted_ms = $1, expires_ms = $2"
    )
    .bind(now)
    .bind(now + 600_000)
    .execute(conn))
    .unwrap();
    execute!(&mut tx, |conn| sqlx::query(
        "UPDATE azami_ledger_events SET occurred_at = $1 WHERE event_type = 'assignment_reported'"
    )
    .bind(now)
    .execute(conn))
    .unwrap();
    execute!(&mut tx, |conn| sqlx::raw_sql(
        "UPDATE azami_direct_deliveries SET member_id = 'first';
         INSERT INTO azami_direct_deliveries
             (delivery_id, kind, team_id, member_id, message_sequence, notice_body)
         SELECT 'non-delivery:' || delivery_id, 'non_delivery', team_id, 'first',
                message_sequence, 'Message notice'
         FROM azami_direct_deliveries WHERE delivery_id = 'delivery:waiting-fixture-3';"
    )
    .execute(conn))
    .unwrap();
    tx.finish(Ok(())).await.unwrap();
    seed_task_claim_notices(&storage).await;

    let cases = [
        ("delivery:waiting-fixture-1", "first", false),
        ("waiting-fixture-5", "first", false),
        ("non-delivery:task-notice:task:failure", "member", false),
        // A failure notice for the sender follows the seat instead.
        ("non-delivery:delivery:waiting-fixture-3", "first", true),
    ];
    let seats = |node: &'static str, window: &'static str| {
        move |member: &str| match (node, member) {
            ("", "first") => (NOTICE_NODE, "window-1", "s1"),
            ("", _) => (NOTICE_NODE, "task-window", "task-session"),
            (node, _) => (node, window, "moved-session"),
        }
    };
    let claim = async |(delivery, member): (&str, &str),
                       (node, window, session): (&str, &str, &str),
                       reference: &str| {
        storage
            .claim_direct_offer(
                delivery,
                node,
                window,
                session,
                &MemberId(member.into()),
                reference,
            )
            .await
            .unwrap()
    };
    for (delivery, member, _) in cases {
        assert_eq!(
            claim((delivery, member), seats("", "")(member), delivery).await,
            Some((delivery.into(), false)),
            "{delivery} must reach its first window"
        );
    }
    for (node, window) in [
        (NOTICE_NODE, "next-window"),
        ("next-node", "next-node-window"),
    ] {
        let mut tx = storage.begin_ledger_write().await.unwrap();
        // Changing the placement clears the window, as it does for a real move.
        execute!(&mut tx, |conn| sqlx::query(
            "UPDATE azami_delivery_seats SET node_id = $1, session_id = 'moved-session',
                 placement_event_id = member_id || $2 WHERE member_id IN ('first', 'member')"
        )
        .bind(node)
        .bind(window)
        .execute(conn))
        .unwrap();
        execute!(&mut tx, |conn| sqlx::query(
            "UPDATE azami_delivery_seats SET window_id = $1 WHERE member_id IN ('first', 'member')"
        )
        .bind(window)
        .execute(conn))
        .unwrap();
        tx.finish(Ok(())).await.unwrap();
        for (delivery, member, follows) in cases {
            let reference = format!("{window}:{delivery}");
            let claimed = claim((delivery, member), seats(node, window)(member), &reference).await;
            assert_eq!(
                claimed,
                follows.then(|| (reference.clone(), false)),
                "{delivery} at {window}"
            );
        }
    }
    crate::test_fixtures::close_pool(&storage).await;
}

#[tokio::test]
async fn sqlite_only_placements_without_a_seat_are_retired() {
    let database = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    only_placements_without_a_seat_are_retired(database.url()).await;
    database.close().unwrap();
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL database"]
async fn postgres_only_placements_without_a_seat_are_retired() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    only_placements_without_a_seat_are_retired(database.url()).await;
}

async fn only_placements_without_a_seat_are_retired(url: &str) {
    let storage = Storage::connect(url).await.unwrap();
    waiting_fixture(&storage, 7, 4)
        .await
        .finish(Ok(()))
        .await
        .unwrap();
    let placements = ["placement-1", "placement-2", "waiting-fixture-1"].map(str::to_owned);
    assert_eq!(
        storage
            .retired_direct_placements(&placements.into())
            .await
            .unwrap(),
        HashSet::from(["waiting-fixture-1".to_owned()])
    );
    crate::test_fixtures::close_pool(&storage).await;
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

#[tokio::test]
async fn sqlite_window_failure_keeps_its_stored_marker_and_ignores_notice_copy() {
    let database = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    window_failure_keeps_its_stored_marker(database.url()).await;
    database.close().unwrap();
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL database"]
async fn postgres_window_failure_keeps_its_stored_marker_and_ignores_notice_copy() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    window_failure_keeps_its_stored_marker(database.url()).await;
}

async fn window_failure_keeps_its_stored_marker(url: &str) {
    let storage = Storage::connect(url).await.unwrap();
    let mut tx = waiting_fixture(&storage, 8, 3).await;
    let delivery = "delivery:waiting-fixture-1";
    let (pane, window) = query!(&mut tx, |conn| {
        sqlx::query_as::<_, (String, String)>(
            "SELECT s.pane_id, s.window_id FROM azami_direct_deliveries d
             JOIN azami_delivery_seats s USING (team_id, member_id) WHERE d.delivery_id = $1",
        )
        .bind(delivery)
        .fetch_one(conn)
    })
    .unwrap();
    tx.finish(Ok(())).await.unwrap();

    let fail = || {
        storage.record_direct_unavailable(
            delivery,
            "waiting-fixture-node",
            &pane,
            &window,
            (false, || None),
            DIRECT_WINDOW_MISSING,
        )
    };
    assert!(fail().await.unwrap().is_some());
    let mut tx = storage.begin_ledger_write().await.unwrap();
    let (reason, notice): (String, String) = query!(&mut tx, |conn| {
        sqlx::query_as(
            "SELECT d.reason, n.notice_body FROM azami_direct_deliveries d
             JOIN azami_direct_deliveries n ON n.delivery_id = 'non-delivery:' || d.delivery_id
             WHERE d.delivery_id = $1",
        )
        .bind(delivery)
        .fetch_one(conn)
    })
    .unwrap();
    assert_eq!(
        reason,
        "The recipient's seated window is no longer available."
    );
    assert!(notice.ends_with(DIRECT_WINDOW_MISSING));
    execute!(&mut tx, |conn| {
        sqlx::query("UPDATE azami_direct_deliveries SET notice_body = $2 WHERE delivery_id = $1")
            .bind(format!("non-delivery:{delivery}"))
            .bind("Reworded notice for display")
            .execute(conn)
    })
    .unwrap();
    tx.finish(Ok(())).await.unwrap();
    assert!(
        fail().await.unwrap().is_none(),
        "different display copy must not repeat the failure"
    );
    crate::test_fixtures::close_pool(&storage).await;
}

#[tokio::test]
async fn sqlite_reconnect_queue_records_persistent_window_loss_once() {
    let database = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    reconnect_queue_records_persistent_window_loss_once(
        Storage::connect(database.url()).await.unwrap(),
    )
    .await;
    database.close().expect("remove the closed SQLite fixture");
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL database"]
async fn postgres_reconnect_queue_records_persistent_window_loss_once() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    reconnect_queue_records_persistent_window_loss_once(
        Storage::connect(database.url()).await.unwrap(),
    )
    .await;
}

async fn reconnect_queue_records_persistent_window_loss_once(storage: Storage) {
    const NODE: &str = "waiting-fixture-node";
    const ORIGIN: &str = "https://worker.example.test";
    const WORKER: [u8; 32] = [77; 32];
    let mut tx = waiting_fixture(&storage, 7, 4).await;
    let delivery: String = query!(&mut tx, |conn| sqlx::query_scalar(
        "SELECT delivery_id FROM azami_direct_deliveries
         WHERE kind = 'message' AND member_id = 'first' ORDER BY delivery_id LIMIT 1"
    )
    .fetch_one(conn))
    .unwrap();
    execute!(&mut tx, |conn| sqlx::query(
        "UPDATE azami_direct_deliveries
         SET offer_route = 'direct', input_unknown = 1, outcome_ms = 1, reason = $2
         WHERE delivery_id = $1"
    )
    .bind(&delivery)
    .bind(reason::CODEX_ENDPOINT_EXPIRED)
    .execute(conn))
    .unwrap();
    let reference = register_direct_reference(
        &mut tx,
        (&delivery, &delivery),
        (NODE, "window-1", "s1"),
        Some("abcdef12"),
    )
    .await
    .unwrap();
    finish(tx, Ok::<(), MessageError>(()), false).await.unwrap();
    crate::test_fixtures::seed_enrolled_worker(&storage, NODE, ORIGIN, &WORKER)
        .await
        .unwrap();

    let unavailable = || {
        storage.record_direct_unavailable(
            &delivery,
            NODE,
            "pane-1",
            "window-1",
            (false, || None),
            DIRECT_WINDOW_MISSING,
        )
    };
    let sender = unavailable().await.unwrap().expect("first sender notice");
    assert_eq!(sender.member.0, "sender");

    // Avoid depending on elapsed real time between the two calls.
    let mut tx = storage.begin_ledger_write().await.unwrap();
    execute!(&mut tx, |conn| sqlx::query(
        "UPDATE azami_direct_deliveries SET outcome_ms = 1 WHERE delivery_id = $1"
    )
    .bind(&delivery)
    .execute(conn))
    .unwrap();
    finish(tx, Ok::<(), MessageError>(()), false).await.unwrap();

    assert!(unavailable().await.unwrap().is_none());
    let mut tx = storage.begin_ledger_read().await.unwrap();
    let (outcome, reason, notices): (Option<i64>, Option<String>, i64) =
        query!(&mut tx, |conn| sqlx::query_as(
            "SELECT d.outcome_ms, d.reason,
              (SELECT COUNT(*) FROM azami_direct_deliveries n WHERE n.delivery_id = $2)
             FROM azami_direct_deliveries d WHERE d.delivery_id = $1"
        )
        .bind(&delivery)
        .bind(format!("{NON_DELIVERY_PREFIX}{delivery}"))
        .fetch_one(conn))
        .unwrap();
    tx.finish(Ok(())).await.unwrap();
    assert_eq!(notices, 1);
    assert_eq!(reason.as_deref(), Some(reason::CODEX_ENDPOINT_EXPIRED));
    assert_eq!(
        outcome,
        Some(1),
        "a repeated window loss must preserve the existing outcome"
    );

    let digest = <Sha256 as sha2::Digest>::digest(reference).into();
    assert_eq!(
        storage
            .record_direct_start(&digest, NODE, "s1", (ORIGIN, &WORKER), |_| None)
            .await
            .unwrap(),
        Some((delivery.clone(), true)),
        "a late Receipt must still settle the original delivery"
    );
    let mut tx = storage.begin_ledger_read().await.unwrap();
    let (started, notice_route): (String, Option<String>) = query!(&mut tx, |conn| sqlx::query_as(
        "SELECT d.state, n.offer_route FROM azami_direct_deliveries d
         JOIN azami_direct_deliveries n ON n.delivery_id = $2 WHERE d.delivery_id = $1"
    )
    .bind(&delivery)
    .bind(format!("{NON_DELIVERY_PREFIX}{delivery}"))
    .fetch_one(conn))
    .unwrap();
    tx.finish(Ok(())).await.unwrap();
    assert_eq!(started, "handed_off");
    assert_eq!(notice_route.as_deref(), Some("suppressed"));
    crate::test_fixtures::close_pool(&storage).await;
}
