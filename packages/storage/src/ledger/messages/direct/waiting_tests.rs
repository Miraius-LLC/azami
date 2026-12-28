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
    .bind(CODEX_THREAD_MISSING)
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
    let run = load_team(&mut tx.0, &team).await.unwrap().unwrap().0;
    assert!(
        register_task_failure(&mut tx, &run, &DeliveryId("delivery:failure".into()), false)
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
                                (true, None),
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
async fn sqlite_direct_retry_follows_the_original_conversation() {
    let database = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    direct_retry_follows_the_original_conversation(database.url()).await;
    database.close().unwrap();
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL database"]
async fn postgres_direct_retry_follows_the_original_conversation() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    direct_retry_follows_the_original_conversation(database.url()).await;
}

const RETRY_MESSAGE: &str = "delivery:waiting-fixture-1";
const RETRY_REPORT: &str = "waiting-fixture-5";
const RETRY_TASK: &str = "non-delivery:task-notice:task:failure";
const RETRY_CLOSURE: &str = "delivery:message:team-close-notice:retry-fixture";

async fn retry_fixture(storage: &Storage) {
    let mut tx = waiting_fixture(storage, 7, 4).await;
    let now = database_time_ms(&mut tx).await.unwrap();
    execute!(&mut tx, |conn| sqlx::query(
        "UPDATE azami_messages SET expires_ms = $1, source_member = 'second'"
    )
    .bind(now + 600_000)
    .execute(conn))
    .unwrap();
    let report = serde_json::json!({
        "facts": {"record_report": {"assignment": "task:report",
            "report": {"id": "report:retry", "kind": "progress", "by": "second"}}},
        "body_sha256": "0".repeat(64)
    });
    execute!(&mut tx, |conn| sqlx::query(
        "UPDATE azami_ledger_events SET occurred_at = $1, transition = $2, actor_member_id = 'second'
         WHERE event_id = 'waiting-fixture-5'"
    )
    .bind(now)
    .bind(report.to_string())
    .execute(conn))
    .unwrap();
    // The pinned notice survives after the Team's seat projection is gone.
    let target = ClosingNoticeTarget {
        node_id: NOTICE_NODE.into(),
        pane_id: "former-pane".into(),
        session_id: "former-session".into(),
        window_id: Some("former-window".into()),
        placement_event_id: "former-placement".into(),
    };
    execute!(&mut tx, |conn| sqlx::raw_sql(
        "INSERT INTO azami_ledger_command_results (command_id, run_id, first_sequence, last_sequence)
         SELECT 'team-close-notice:retry-fixture', run_id, first_sequence, last_sequence
         FROM azami_ledger_command_results WHERE command_id = 'waiting-fixture-3';
         UPDATE azami_direct_deliveries SET delivery_id = 'delivery:message:team-close-notice:retry-fixture',
             team_id = 'run:closed', member_id = 'member' WHERE delivery_id = 'delivery:waiting-fixture-3';"
    ).execute(conn)).unwrap();
    execute!(&mut tx, |conn| sqlx::query(
        "UPDATE azami_messages SET command_id = 'team-close-notice:retry-fixture',
            source_team = '', source_member = '', recipient_team = 'run:closed', recipient_member = 'member',
            accepted_ms = $1, intent = $2 WHERE command_id = 'waiting-fixture-3'"
    ).bind(now).bind(serde_json::to_string(&target).unwrap()).execute(conn)).unwrap();
    execute!(&mut tx, |conn| sqlx::query(
        "INSERT INTO azami_message_notices (command_id, delivery_id, team_id, member_id, node_id, deadline_ms, state)
         VALUES ('team-close-notice:retry-fixture', $1, 'run:closed', 'member', $2, $3, 'pending')"
    ).bind(RETRY_CLOSURE).bind(NOTICE_NODE).bind(now + 60_000).execute(conn)).unwrap();
    tx.finish(Ok(())).await.unwrap();
    seed_task_claim_notices(storage).await;
    let mut tx = storage.begin_ledger_write().await.unwrap();
    execute!(&mut tx, |conn| sqlx::query(
        "UPDATE azami_direct_deliveries SET team_id = 'run:task-notices', member_id = 'member'
         WHERE delivery_id = $1"
    )
    .bind(RETRY_REPORT)
    .execute(conn))
    .unwrap();
    tx.finish(Ok(())).await.unwrap();
}

async fn retry_claim(
    storage: &Storage,
    id: &str,
    node: &str,
    (pane, window, session): (&str, &str, &str),
    member: &MemberId,
    reference: &str,
) -> Option<(String, bool)> {
    storage
        .claim_direct_offer_with_body(
            id,
            node,
            (Some(pane), window, session),
            (member, DirectWindowKind::Adapter),
            reference,
        )
        .await
        .unwrap()
        .map(|(reference, retry, _, _)| (reference, retry))
}

async fn direct_retry_follows_the_original_conversation(url: &str) {
    use crate::writer_diagnostics::TEST_WRITER_COUNT;
    use std::cell::Cell;

    let storage = Storage::connect(url).await.unwrap();
    retry_fixture(&storage).await;
    let cases = [
        (
            RETRY_MESSAGE,
            "run:waiting-fixture",
            "first",
            ("pane-1", "window-1", "s1"),
        ),
        (
            RETRY_REPORT,
            "run:task-notices",
            "member",
            ("task-pane", "task-window", "task-session"),
        ),
        (
            RETRY_TASK,
            "run:task-notices",
            "member",
            ("task-pane", "task-window", "task-session"),
        ),
    ];
    for (index, (id, _, member, target)) in cases.iter().copied().enumerate() {
        assert_eq!(
            retry_claim(
                &storage,
                id,
                NOTICE_NODE,
                target,
                &MemberId(member.into()),
                &format!("original-{index}")
            )
            .await,
            Some((format!("original-{index}"), false))
        );
    }
    let mut tx = storage.begin_ledger_write().await.unwrap();
    execute!(&mut tx, |conn| sqlx::query(
        "UPDATE azami_direct_deliveries SET input_unknown = 1
         WHERE delivery_id IN ($1, $2, $3)"
    )
    .bind(RETRY_MESSAGE)
    .bind(RETRY_REPORT)
    .bind(RETRY_TASK)
    .execute(conn))
    .unwrap();
    tx.finish(Ok(())).await.unwrap();

    let mut empty_writes = Vec::new();
    for (label, node, new_window, new_session) in [
        ("Node", "other-node", None, None),
        ("window", NOTICE_NODE, Some("moved-window"), None),
        ("session", NOTICE_NODE, None, Some("moved-session")),
    ] {
        for (_, team, member, (pane, window, session)) in cases {
            crate::test_fixtures::place_direct_notice_sender(
                &storage,
                team,
                member,
                &SeatBinding {
                    node_id: node.into(),
                    pane_id: pane.into(),
                    window_id: Some(new_window.unwrap_or(window).into()),
                    session_id: new_session.unwrap_or(session).into(),
                },
            )
            .await
            .unwrap();
        }
        for pass in 1..=2 {
            for (id, _, member, (pane, window, session)) in cases {
                let window = new_window.unwrap_or(window);
                let session = new_session.unwrap_or(session);
                let mut rejected = false;
                let writes = TEST_WRITER_COUNT
                    .scope(Cell::new(0), async {
                        let rows = storage.waiting_direct_messages(node, None).await.unwrap();
                        if rows.iter().any(|row| row.delivery_id == id) {
                            let claim = retry_claim(
                                &storage,
                                id,
                                node,
                                (pane, window, session),
                                &MemberId(member.into()),
                                "unexpected",
                            )
                            .await;
                            assert!(
                                claim.is_none(),
                                "{id} must never claim a moved conversation"
                            );
                            assert!(
                                storage
                                    .record_direct_unavailable(
                                        id,
                                        node,
                                        pane,
                                        window,
                                        (false, Some((session, DirectWindowKind::Adapter))),
                                        "No current offer"
                                    )
                                    .await
                                    .unwrap()
                                    .is_none()
                            );
                            rejected = true;
                        }
                        TEST_WRITER_COUNT.with(Cell::get)
                    })
                    .await;
                println!("{id} moved {label}, pass {pass}: {writes} writes");
                if rejected || writes != 0 {
                    empty_writes.push((id, label, pass, writes));
                }
            }
        }
        if label == "window" {
            assert_move_notices_once(&storage).await;
        }
    }

    for (index, (id, team, member, (pane, window, session))) in cases.iter().copied().enumerate() {
        let member = MemberId(member.into());
        crate::test_fixtures::place_direct_notice_sender(
            &storage,
            team,
            &member.0,
            &SeatBinding {
                node_id: NOTICE_NODE.into(),
                pane_id: pane.into(),
                window_id: Some(window.into()),
                session_id: session.into(),
            },
        )
        .await
        .unwrap();
        assert!(
            storage
                .waiting_direct_messages(NOTICE_NODE, None)
                .await
                .unwrap()
                .iter()
                .any(|row| row.delivery_id == id)
        );
        assert_eq!(
            retry_claim(
                &storage,
                id,
                NOTICE_NODE,
                (pane, window, session),
                &member,
                "return"
            )
            .await,
            Some((format!("original-{index}"), true))
        );
    }

    let mut tx = storage.begin_ledger_write().await.unwrap();
    execute!(&mut tx, |conn| sqlx::query(
        "UPDATE azami_direct_deliveries SET input_unknown = 2 WHERE delivery_id IN ($1, $2, $3)"
    )
    .bind(RETRY_MESSAGE)
    .bind(RETRY_REPORT)
    .bind(RETRY_TASK)
    .execute(conn))
    .unwrap();
    tx.finish(Ok(())).await.unwrap();
    for (index, (id, team, member, (pane, window, _))) in cases.iter().copied().enumerate() {
        let session = "confirmed-refusal-destination";
        crate::test_fixtures::place_direct_notice_sender(
            &storage,
            team,
            member,
            &SeatBinding {
                node_id: NOTICE_NODE.into(),
                pane_id: pane.into(),
                window_id: Some(window.into()),
                session_id: session.into(),
            },
        )
        .await
        .unwrap();
        assert!(
            storage
                .waiting_direct_messages(NOTICE_NODE, None)
                .await
                .unwrap()
                .iter()
                .any(|row| row.delivery_id == id)
        );
        let reference = format!("after-refusal-{index}");
        assert_eq!(
            retry_claim(
                &storage,
                id,
                NOTICE_NODE,
                (pane, window, session),
                &MemberId(member.into()),
                &reference
            )
            .await,
            Some((reference, false))
        );
    }

    let closing = MemberId("member".into());
    let rows = storage
        .waiting_direct_messages_for_window(NOTICE_NODE, Some("new-pane"), Some("former-window"))
        .await
        .unwrap();
    assert!(
        rows.ready
            .iter()
            .any(|row| row.delivery_id == RETRY_CLOSURE)
    );
    assert!(
        retry_claim(
            &storage,
            RETRY_CLOSURE,
            NOTICE_NODE,
            ("new-pane", "former-window", "wrong-session"),
            &closing,
            "bad-closure"
        )
        .await
        .is_none()
    );
    let closure = retry_claim(
        &storage,
        RETRY_CLOSURE,
        NOTICE_NODE,
        ("new-pane", "former-window", "former-session"),
        &closing,
        "closure-ref",
    )
    .await;
    println!("closure at renamed pane: {closure:?}");
    assert!(
        empty_writes.is_empty() && closure == Some(("closure-ref".into(), false)),
        "empty writer transactions: {empty_writes:?}; closure: {closure:?}"
    );
}

async fn assert_move_notices_once(storage: &Storage) {
    let message_team = RunId("run:waiting-fixture".into());
    let report_team = RunId("run:task-notices".into());
    let sender = MessageEndpoint {
        team: message_team.clone(),
        member: MemberId("second".into()),
    };
    let mut tx = storage.begin_ledger_write().await.unwrap();
    let run = load_team(&mut tx.0, &report_team).await.unwrap().unwrap().0;
    for _ in 0..2 {
        record_moved_message_notices(
            &mut tx,
            &message_team,
            Some(&MemberId("first".into())),
            Some("moved-window"),
        )
        .await
        .unwrap();
        retarget_coordinator_deliveries(&mut tx, &run)
            .await
            .unwrap();
    }
    tx.finish(Ok(())).await.unwrap();
    crate::test_fixtures::seed_enrolled_worker(
        storage,
        NOTICE_NODE,
        NOTICE_ORIGIN,
        &NOTICE_CREDENTIAL,
    )
    .await
    .unwrap();
    for (team, id) in [(&message_team, RETRY_MESSAGE), (&report_team, RETRY_REPORT)] {
        assert_eq!(
            storage
                .pending_moved_message_senders(team)
                .await
                .unwrap()
                .as_slice(),
            std::slice::from_ref(&sender)
        );
        let id = format!("non-delivery:{id}");
        let rows = storage
            .waiting_direct_messages(NOTICE_NODE, Some("pane-2"))
            .await
            .unwrap();
        let mut notices = rows.iter().filter(|row| row.delivery_id == id);
        let notice = notices.next().unwrap();
        let content = notice.notice.as_ref().unwrap();
        assert!(content.input_unknown);
        assert_eq!(content.reason, MOVED_SEAT_REASON);
        assert!(notices.next().is_none());

        assert!(
            retry_claim(
                storage,
                &id,
                NOTICE_NODE,
                ("pane-2", "window-2", "s2"),
                &sender.member,
                &id
            )
            .await
            .is_some()
        );
        assert!(
            storage
                .record_direct_message_outcome(
                    &id,
                    NOTICE_NODE,
                    ("window-2", Some(&notice.placement_event_id)),
                    (NOTICE_ORIGIN, &NOTICE_CREDENTIAL),
                    DirectMessageOutcome::HandedOff,
                )
                .await
                .unwrap()
                .0
        );
        assert!(
            storage
                .pending_moved_message_senders(team)
                .await
                .unwrap()
                .is_empty()
        );
    }
}

#[tokio::test]
async fn sqlite_direct_retry_uses_the_reference_index() {
    let database = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    direct_retry_uses_the_reference_index(database.url(), false).await;
    database.close().unwrap();
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL database"]
async fn postgres_direct_retry_uses_the_reference_index() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    direct_retry_uses_the_reference_index(database.url(), true).await;
}

async fn direct_retry_uses_the_reference_index(url: &str, postgres: bool) {
    let storage = Storage::connect(url).await.unwrap();
    let mut tx = waiting_fixture(&storage, 503, 500).await;
    let generated_digest = if postgres { "BYTEA" } else { "BLOB" };
    let fixture = format!(
        "UPDATE azami_direct_deliveries SET member_id = 'first', offer_route = 'direct', input_unknown = 1
         WHERE kind = 'message';
         UPDATE azami_direct_deliveries SET state = 'handed_off' WHERE kind <> 'message';
         WITH RECURSIVE ordinal(n) AS (
             VALUES (1) UNION ALL SELECT n + 1 FROM ordinal WHERE n < 100000
         )
         INSERT INTO azami_delivery_references
             (digest, delivery_id, bind_command_id, direct_node, direct_window, direct_session, direct_reference)
         SELECT CAST('digest-' || n AS {generated_digest}), 'delivery:waiting-fixture-' || n,
             'command-' || n, 'waiting-fixture-node', 'window-1', 's1', 'reference-' || n
         FROM ordinal;
         ANALYZE;"
    );
    execute!(&mut tx, |conn| sqlx::raw_sql(sqlx::AssertSqlSafe(
        fixture.as_str()
    ))
    .execute(conn))
    .unwrap();
    let sql = waiting_statement(postgres);
    assert_eq!(waiting_rows(&mut tx, &sql, None).await.len(), 500);
    match tx.connection() {
        LedgerConnection::Sqlite(conn) => {
            let explain = format!("EXPLAIN QUERY PLAN {sql}");
            let rows: Vec<(i64, i64, i64, String)> = bind_waiting!(
                sqlx::query_as(sqlx::AssertSqlSafe(explain.as_str())),
                None::<&str>
            )
            .fetch_all(conn)
            .await
            .unwrap();
            let plan = rows
                .iter()
                .map(|row| row.3.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            println!("{plan}");
            assert!(plan.contains("SEARCH r USING INDEX azami_direct_references_by_session"));
            assert!(
                !plan
                    .lines()
                    .any(|line| line == "SCAN r" || line.starts_with("SCAN r USING"))
            );
        }
        LedgerConnection::Postgres(conn) => {
            let prepared = format!("PREPARE direct_retry_plan AS {sql}");
            sqlx::query(sqlx::AssertSqlSafe(prepared.as_str()))
                .execute(&mut *conn)
                .await
                .unwrap();
            let explain = format!(
                "EXPLAIN (ANALYZE, TIMING OFF, FORMAT JSON)
                 EXECUTE direct_retry_plan ('waiting-fixture-node', NULL, 20, NULL, 0, {}, '', '', '')",
                NON_DELIVERY_PREFIX.len() + 1
            );
            for mode in [
                "SET LOCAL plan_cache_mode = force_custom_plan",
                "SET LOCAL plan_cache_mode = force_generic_plan",
            ] {
                sqlx::query(sqlx::AssertSqlSafe(mode))
                    .execute(&mut *conn)
                    .await
                    .unwrap();
                let plan: Value = sqlx::query_scalar(sqlx::AssertSqlSafe(explain.as_str()))
                    .fetch_one(&mut *conn)
                    .await
                    .unwrap();
                println!("{mode}: {plan}");
                assert_eq!(plan[0]["Plan"]["Actual Rows"].as_f64(), Some(500.0));
                assert!(reference_index_is_bounded(&plan[0]["Plan"]));
                assert!(!has_reference_full_scan(&plan[0]["Plan"]));
            }
            let mode_counts: (i64, i64) = sqlx::query_as(
                "SELECT custom_plans, generic_plans FROM pg_prepared_statements WHERE name = 'direct_retry_plan'"
            ).fetch_one(&mut *conn).await.unwrap();
            assert_eq!(mode_counts, (1, 1));
            sqlx::query("DEALLOCATE direct_retry_plan")
                .execute(conn)
                .await
                .unwrap();
        }
    }
    tx.finish(Ok(())).await.unwrap();
}

fn reference_index_is_bounded(plan: &Value) -> bool {
    (plan["Index Name"] == "azami_direct_references_by_session"
        && plan["Actual Loops"].as_u64() == Some(500)
        && plan["Actual Rows"].as_f64() == Some(1.0))
        || plan["Plans"]
            .as_array()
            .is_some_and(|children| children.iter().any(reference_index_is_bounded))
}

fn has_reference_full_scan(plan: &Value) -> bool {
    (plan["Relation Name"] == "azami_delivery_references" && plan["Node Type"] == "Seq Scan")
        || plan["Plans"]
            .as_array()
            .is_some_and(|children| children.iter().any(has_reference_full_scan))
}
