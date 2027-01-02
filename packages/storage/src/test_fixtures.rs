//! Fault injection for disposable storage fixtures.

/// Count read transactions begun by this isolated Storage instance.
#[cfg(any(test, feature = "test-fixtures"))]
pub fn ledger_read_count(storage: &Storage) -> u64 {
    storage
        .ledger_reads
        .load(std::sync::atomic::Ordering::Relaxed)
}

use std::cell::RefCell;

use azami_formation::{DeliveryId, MemberId, Run, RunEvent, RunId, RunTransition, SeatBinding};
use tokio::sync::oneshot;

type TaskReplayOrderPause = (oneshot::Sender<()>, oneshot::Receiver<()>);

tokio::task_local! {
    static TASK_REPLAY_ORDER_PAUSE: RefCell<Option<TaskReplayOrderPause>>;
}

/// Pause this replay after an earlier Task blocks its replacement offer.
pub async fn with_task_replay_order_pause<T>(
    reached: oneshot::Sender<()>,
    resume: oneshot::Receiver<()>,
    replay: impl Future<Output = T>,
) -> T {
    TASK_REPLAY_ORDER_PAUSE
        .scope(RefCell::new(Some((reached, resume))), replay)
        .await
}

pub(crate) async fn pause_blocked_task_replay() {
    let pause = TASK_REPLAY_ORDER_PAUSE
        .try_with(|pause| pause.borrow_mut().take())
        .ok()
        .flatten();
    if let Some((reached, resume)) = pause {
        let _ = reached.send(());
        let _ = resume.await;
    }
}

tokio::task_local! {
    static RUN_EVENT_READS: std::cell::Cell<(usize, usize)>;
    static WRITER_ACQUISITIONS: std::cell::Cell<usize>;
    static COLD_SNAPSHOT_REPLAYS: std::cell::Cell<(usize, usize)>;
    static MEMBER_READ_SNAPSHOTS: std::cell::Cell<usize>;
}

/// Count verified Member read snapshots opened by this future.
pub async fn count_member_read_snapshots<T>(operation: impl Future<Output = T>) -> (T, usize) {
    MEMBER_READ_SNAPSHOTS
        .scope(std::cell::Cell::new(0), async {
            let result = operation.await;
            (result, MEMBER_READ_SNAPSHOTS.with(std::cell::Cell::get))
        })
        .await
}

#[cfg(feature = "test-fixtures")]
pub(crate) fn record_member_read_snapshot() {
    let _ = MEMBER_READ_SNAPSHOTS.try_with(|count| count.set(count.get() + 1));
}

/// Count Ledger writer acquisition attempts made by this future.
pub async fn count_writer_acquisitions<T>(operation: impl Future<Output = T>) -> (T, usize) {
    WRITER_ACQUISITIONS
        .scope(std::cell::Cell::new(0), async {
            let result = operation.await;
            (result, WRITER_ACQUISITIONS.with(std::cell::Cell::get))
        })
        .await
}

#[cfg(any(test, feature = "test-fixtures"))]
pub(crate) fn record_writer_acquisition() {
    let _ = WRITER_ACQUISITIONS.try_with(|count| count.set(count.get() + 1));
}

/// Count complete Run history reads and Event rows returned in this future.
pub async fn count_run_event_reads<T>(operation: impl Future<Output = T>) -> (T, (usize, usize)) {
    RUN_EVENT_READS
        .scope(std::cell::Cell::new((0, 0)), async {
            let result = operation.await;
            (result, RUN_EVENT_READS.with(std::cell::Cell::get))
        })
        .await
}

pub(crate) fn record_run_event_read(rows: usize) {
    let _ = RUN_EVENT_READS.try_with(|count| {
        let (reads, previous_rows) = count.get();
        count.set((reads + 1, previous_rows + rows));
    });
}

/// Count complete cold snapshot replays and their Event rows in this future.
pub async fn count_cold_snapshot_replays<T>(
    operation: impl Future<Output = T>,
) -> (T, (usize, usize)) {
    COLD_SNAPSHOT_REPLAYS
        .scope(std::cell::Cell::new((0, 0)), async {
            let result = operation.await;
            (result, COLD_SNAPSHOT_REPLAYS.with(std::cell::Cell::get))
        })
        .await
}

#[cfg(any(test, feature = "test-fixtures"))]
pub(crate) fn record_cold_snapshot_replay(rows: usize) {
    let _ = COLD_SNAPSHOT_REPLAYS.try_with(|count| {
        let (replays, previous_rows) = count.get();
        count.set((replays + 1, previous_rows + rows));
    });
}

/// Add 20,000 synthetic Message Events to a disposable Run.
/// # Errors
/// Returns an error if the fixture cannot append the Events.
pub async fn seed_reoffer_trial_history(storage: &Storage, run: &RunId) -> Result<(), LedgerError> {
    seed_message_history(
        storage,
        run,
        &azami_formation::MemberId("coordinator-member".into()),
        20_000,
    )
    .await
}

/// Append fixture-only Message Events in one transaction on either backend.
///
/// # Errors
/// Returns an error if the fixture cannot append the Events.
pub async fn seed_message_history(
    storage: &Storage,
    run: &RunId,
    member: &azami_formation::MemberId,
    count: i64,
) -> Result<(), LedgerError> {
    let mut tx = crate::ledger::ledger_write!(storage).await?;
    let payload = serde_json::json!({"message_recorded": {"by": member.0}}).to_string();
    const SQL: &str = "WITH RECURSIVE ordinal(n) AS (
                            SELECT CAST(1 AS BIGINT) WHERE $2 > 0 UNION ALL SELECT n + 1 FROM ordinal WHERE n < $2
                        )
                        INSERT INTO azami_ledger_events
                            (event_id, run_id, event_type, schema_version, occurred_at, transition)
                        SELECT $1 || '-fixture-message-' || n, $1, 'message_recorded', 1, 5, $3
                        FROM ordinal";
    let result = match tx.connection() {
        LedgerConnection::Sqlite(db) => sqlx::query(SQL)
            .bind(&run.0)
            .bind(count)
            .bind(&payload)
            .execute(db)
            .await
            .map(|_| ()),
        LedgerConnection::Postgres(db) => sqlx::query(SQL)
            .bind(&run.0)
            .bind(count)
            .bind(&payload)
            .execute(db)
            .await
            .map(|_| ()),
    }
    .map_err(|_| LedgerError::Write);
    tx.finish(result).await
}

use crate::{
    LedgerActor, LedgerError, NewLedgerEvent, Storage,
    ledger::{LedgerConnection, append_worker_event_in_write, read_run_events_through},
};

/// Backdate a disposable input admission without changing its lease duration.
///
/// # Errors
/// Returns a storage error unless exactly one admission is updated.
pub async fn backdate_fixture_input_admission(
    storage: &Storage,
    event: &str,
    age_ms: i64,
) -> Result<(), LedgerError> {
    let mut tx = storage.begin_named_ledger_write("test_fixture").await?;
    let result = async {
        let changed = match tx.connection() {
            LedgerConnection::Sqlite(connection) => sqlx::query(
                "UPDATE azami_ledger_events SET occurred_at = occurred_at - $2,
             transition = json_set(transition, '$.delivery_input_admitted.abandon_after_ms',
                json_extract(transition, '$.delivery_input_admitted.abandon_after_ms') - $2)
             WHERE event_id = $1 AND event_type = 'delivery_input_admitted'",
            )
            .bind(event)
            .bind(age_ms)
            .execute(connection)
            .await
            .map(|result| result.rows_affected()),
            LedgerConnection::Postgres(connection) => sqlx::query(
                "UPDATE azami_ledger_events SET occurred_at = occurred_at - $2,
                 transition = jsonb_set(transition::jsonb, '{delivery_input_admitted,abandon_after_ms}',
                     to_jsonb((transition::jsonb #>> '{delivery_input_admitted,abandon_after_ms}')::bigint - $2))::text
                 WHERE event_id = $1 AND event_type = 'delivery_input_admitted'",
            )
            .bind(event)
            .bind(age_ms)
            .execute(connection)
            .await
            .map(|result| result.rows_affected()),
        }
        .map_err(|_| LedgerError::Write)?;
        if changed != 1 {
            return Err(LedgerError::InvalidEvent);
        }
        Ok(())
    }
    .await;
    tx.finish(result).await
}

/// Backdate the attachment of a disposable fixture seat.
///
/// # Errors
/// Returns a storage error unless exactly one attachment is updated.
pub async fn age_fixture_session_attachment(
    storage: &Storage,
    run: &RunId,
    member: &azami_formation::MemberId,
) -> Result<(), LedgerError> {
    let mut tx = storage.begin_named_ledger_write("test_fixture").await?;
    const SQL: &str = "UPDATE azami_ledger_events SET occurred_at = occurred_at - 60000
        WHERE event_id = (SELECT 'seat-session:' || placement_event_id
                          FROM azami_delivery_seats WHERE team_id = $1 AND member_id = $2)";
    macro_rules! update {
        ($conn:expr) => {
            sqlx::query(SQL)
                .bind(&run.0)
                .bind(&member.0)
                .execute($conn)
                .await
                .map(|result| result.rows_affected())
        };
    }
    let result = match tx.connection() {
        LedgerConnection::Sqlite(conn) => update!(conn),
        LedgerConnection::Postgres(conn) => update!(conn),
    }
    .map_err(|_| LedgerError::Write)
    .and_then(|count| {
        if count == 1 {
            Ok(())
        } else {
            Err(LedgerError::InvalidEvent)
        }
    });
    tx.finish(result).await
}

/// Count senders that will be told an ended process never started their input.
///
/// # Errors
/// Returns a storage error if the notices cannot be read.
pub async fn unconfirmed_start_notices(storage: &Storage) -> Result<i64, LedgerError> {
    let mut tx = storage.begin_ledger_read().await?;
    let sql = "SELECT COUNT(*) FROM azami_direct_deliveries
               WHERE state = 'waiting' AND delivery_id LIKE 'start-unconfirmed:%'
                 AND offer_route IS NULL AND input_unknown = 0";
    let result = match tx.connection() {
        LedgerConnection::Sqlite(conn) => sqlx::query_scalar(sql).fetch_one(conn).await,
        LedgerConnection::Postgres(conn) => sqlx::query_scalar(sql).fetch_one(conn).await,
    };
    tx.finish(result.map_err(|_| LedgerError::Read)).await
}

/// Move every recorded handoff and start into the past.
///
/// # Errors
/// Returns a storage error if the recorded times cannot be updated.
pub async fn age_direct_handoffs(storage: &Storage, elapsed_ms: i64) -> Result<(), LedgerError> {
    let mut tx = storage.begin_named_ledger_write("test_fixture").await?;
    let sql = "UPDATE azami_direct_deliveries
               SET outcome_ms = outcome_ms - $1, started_ms = started_ms - $1
               WHERE outcome_ms IS NOT NULL OR started_ms IS NOT NULL";
    let result = match tx.connection() {
        LedgerConnection::Sqlite(conn) => sqlx::query(sql)
            .bind(elapsed_ms)
            .execute(conn)
            .await
            .map(|_| ()),
        LedgerConnection::Postgres(conn) => sqlx::query(sql)
            .bind(elapsed_ms)
            .execute(conn)
            .await
            .map(|_| ()),
    };
    tx.finish(result.map_err(|_| LedgerError::Write)).await
}

/// Expire a fixture Message and return its previous deadline.
///
/// # Errors
/// Returns a storage error if the fixture cannot be expired.
pub async fn expire_fixture_message(storage: &Storage, delivery: &str) -> Result<i64, LedgerError> {
    let mut tx = storage.begin_named_ledger_write("test_fixture").await?;
    let deadline = crate::ledger::database_time_ms(&mut tx).await? - 1;
    let select = "SELECT m.expires_ms FROM azami_messages m
        JOIN azami_direct_deliveries d ON d.message_sequence = m.sequence WHERE d.delivery_id = $1";
    let update = "UPDATE azami_messages SET expires_ms = $2 WHERE sequence =
        (SELECT message_sequence FROM azami_direct_deliveries WHERE delivery_id = $1)";
    let result = async {
        macro_rules! update_expiry {
            ($conn:expr) => {{
                let previous = sqlx::query_scalar::<_, i64>(select)
                    .bind(delivery)
                    .fetch_one(&mut *$conn)
                    .await?;
                sqlx::query(update)
                    .bind(delivery)
                    .bind(deadline)
                    .execute(&mut *$conn)
                    .await?;
                Ok(previous)
            }};
        }
        match tx.connection() {
            LedgerConnection::Sqlite(conn) => update_expiry!(conn),
            LedgerConnection::Postgres(conn) => update_expiry!(conn),
        }
    }
    .await
    .map_err(|_: sqlx::Error| LedgerError::Write);
    tx.finish(result).await
}

/// Replace the body of a fixture Message with invalid UTF-8.
///
/// # Errors
/// Returns an error if exactly one fixture body cannot be updated.
pub async fn corrupt_fixture_message_body(
    storage: &Storage,
    delivery: &str,
) -> Result<(), LedgerError> {
    let mut tx = crate::ledger::ledger_write!(storage).await?;
    let sql = "UPDATE azami_message_bodies SET body = $2 WHERE sequence =
               (SELECT message_sequence FROM azami_direct_deliveries WHERE delivery_id = $1)";
    let invalid = [0xff_u8];
    let result = match tx.connection() {
        LedgerConnection::Sqlite(conn) => sqlx::query(sql)
            .bind(delivery)
            .bind(&invalid[..])
            .execute(conn)
            .await
            .map(|result| result.rows_affected()),
        LedgerConnection::Postgres(conn) => sqlx::query(sql)
            .bind(delivery)
            .bind(&invalid[..])
            .execute(conn)
            .await
            .map(|result| result.rows_affected()),
    };
    let result = result.map_err(|_| LedgerError::Write).and_then(|rows| {
        if rows == 1 {
            Ok(())
        } else {
            Err(LedgerError::InvalidEvent)
        }
    });
    tx.finish(result).await
}

/// Persist the early refusal that a previous Server could write before a local retry.
/// # Errors
/// Returns an error if the fixture delivery does not exist or cannot be updated.
pub async fn save_legacy_direct_refusal(
    storage: &Storage,
    delivery: &str,
) -> Result<(), LedgerError> {
    let mut tx = crate::ledger::ledger_write!(storage).await?;
    let sql = "UPDATE azami_direct_deliveries SET input_unknown = 0, outcome_ms = 1,
               reason = 'The endpoint rejected input before accepting it.'
               WHERE delivery_id = $1 RETURNING delivery_id";
    let updated = match tx.connection() {
        LedgerConnection::Sqlite(conn) => {
            sqlx::query_scalar::<_, String>(sql)
                .bind(delivery)
                .fetch_one(conn)
                .await
        }
        LedgerConnection::Postgres(conn) => {
            sqlx::query_scalar::<_, String>(sql)
                .bind(delivery)
                .fetch_one(conn)
                .await
        }
    };
    tx.finish(updated.map(|_| ()).map_err(|_| LedgerError::Write))
        .await
}

/// Read the stored evidence and the previous Server's interpretation of it.
/// # Errors
/// Returns an error if the fixture delivery cannot be read.
pub async fn direct_input_evidence(
    storage: &Storage,
    delivery: &str,
) -> Result<(i32, bool, Option<String>), LedgerError> {
    let mut tx = storage.begin_ledger_read().await?;
    let sql = "SELECT input_unknown, input_unknown <> 0, offer_route FROM azami_direct_deliveries
               WHERE delivery_id = $1";
    let result = match tx.connection() {
        LedgerConnection::Sqlite(conn) => sqlx::query_as(sql).bind(delivery).fetch_one(conn).await,
        LedgerConnection::Postgres(conn) => {
            sqlx::query_as(sql).bind(delivery).fetch_one(conn).await
        }
    };
    tx.finish(result.map_err(|_| LedgerError::Read)).await
}

/// Fill all but one global Message notice slot in a disposable SQLite Ledger.
///
/// # Errors
/// Requires an existing Member binding and writable notice tables.
pub async fn fill_fixture_notice_capacity(
    storage: &Storage,
    team: &RunId,
    member: &MemberId,
) -> Result<(), LedgerError> {
    let mut tx = crate::ledger::ledger_write!(storage).await?;
    let result = async {
        let events = read_run_events_through(tx.connection(), team, i64::MAX).await?;
        let history = events.into_iter().map(|row| row.entry.event).collect::<Vec<_>>();
        let run = Run::replay(&history).map_err(|_| LedgerError::InvalidEvent)?;
        let binding = run.seat_binding(member).ok_or(LedgerError::InvalidCommand)?;
        let now = crate::ledger::database_time_ms(&mut tx).await?;
        for slot in 1..=255 {
            let command = format!("capacity-fixture-{slot}");
            let delivery = DeliveryId(format!("delivery:message:{command}"));
            let sequence = append_worker_event_in_write(
                &mut tx,
                &NewLedgerEvent {
                    event_id: delivery.0.clone(),
                    occurred_at: now,
                    source_at: None,
                    actor: LedgerActor::default(),
                    node_id: Some(binding.node_id.clone()),
                    command_id: None,
                    causation_id: Some(format!("message:{command}")),
                    event: RunEvent {
                        run: team.clone(),
                        transition: RunTransition::RegisterMessageNotice {
                            delivery: delivery.clone(),
                            member: member.clone(),
                            destination: binding.clone(),
                        },
                    },
                },
            )
            .await?;
            let LedgerConnection::Sqlite(conn) = tx.connection() else {
                return Err(LedgerError::InvalidCommand);
            };
            sqlx::query(
                "INSERT INTO azami_ledger_command_results (command_id, run_id, first_sequence, last_sequence)
                 VALUES ($1, $2, $3, $3)",
            )
            .bind(&command)
            .bind(&team.0)
            .bind(sequence)
            .execute(&mut *conn)
            .await
            .map_err(|_| LedgerError::Write)?;
            sqlx::query(
                "INSERT INTO azami_message_notices
                     (command_id, delivery_id, team_id, member_id, node_id, deadline_ms, state)
                 VALUES ($1, $2, $3, $4, $5, $6, 'pending')",
            )
            .bind(&command)
            .bind(&delivery.0)
            .bind(&team.0)
            .bind(&member.0)
            .bind(&binding.node_id)
            .bind(now.saturating_add(300_000))
            .execute(conn)
            .await
            .map_err(|_| LedgerError::Write)?;
        }
        Ok(())
    }
    .await;
    tx.finish(result).await
}

/// Count reservations in a disposable Ledger.
pub async fn fixture_message_preparation_count(storage: &Storage) -> Result<i64, LedgerError> {
    let mut tx = storage.begin_ledger_read().await?;
    let result = match tx.connection() {
        LedgerConnection::Sqlite(conn) => {
            sqlx::query_scalar("SELECT COUNT(*) FROM azami_message_preparations")
                .fetch_one(conn)
                .await
                .map_err(|_| LedgerError::Read)
        }
        LedgerConnection::Postgres(conn) => {
            sqlx::query_scalar("SELECT COUNT(*) FROM azami_message_preparations")
                .fetch_one(conn)
                .await
                .map_err(|_| LedgerError::Read)
        }
    };
    tx.finish(result).await
}

/// Count ordinary notices and coordinator guides pending in a disposable SQLite Ledger.
///
/// # Errors
/// Returns a Ledger error if reading the fixture notice table fails.
pub async fn fixture_pending_notice_counts(storage: &Storage) -> Result<(i64, i64), LedgerError> {
    let mut tx = storage.begin_ledger_read().await?;
    let result = match tx.connection() {
        LedgerConnection::Sqlite(conn) => sqlx::query_as(
            "SELECT COUNT(CASE WHEN guide_team_name IS NULL THEN 1 END),
                    COUNT(guide_team_name) FROM azami_message_notices WHERE state = 'pending'",
        )
        .fetch_one(conn)
        .await
        .map_err(|_| LedgerError::Read),
        LedgerConnection::Postgres(_) => Err(LedgerError::InvalidCommand),
    };
    tx.finish(result).await
}

/// Count direct delivery rows and Events in a disposable Ledger.
/// # Errors
/// Returns a Ledger error if either count cannot be read.
pub async fn direct_delivery_row_counts(storage: &Storage) -> Result<(i64, i64), LedgerError> {
    let mut tx = storage.begin_ledger_read().await?;
    let sql = "SELECT (SELECT COUNT(*) FROM azami_direct_deliveries),
                      (SELECT COUNT(*) FROM azami_ledger_events)";
    let result = match tx.connection() {
        LedgerConnection::Sqlite(conn) => sqlx::query_as(sql).fetch_one(conn).await,
        LedgerConnection::Postgres(conn) => sqlx::query_as(sql).fetch_one(conn).await,
    };
    tx.finish(result.map_err(|_| LedgerError::Read)).await
}

/// Count copies of a Message body in a disposable Ledger.
///
/// # Errors
/// Returns a Ledger error if the body table cannot be read.
pub async fn fixture_message_body_count(storage: &Storage, body: &str) -> Result<i64, LedgerError> {
    let mut tx = storage.begin_ledger_read().await?;
    let sql = "SELECT COUNT(*) FROM azami_message_bodies WHERE body = $1";
    let result = match tx.connection() {
        LedgerConnection::Sqlite(conn) => {
            sqlx::query_scalar(sql)
                .bind(body.as_bytes())
                .fetch_one(conn)
                .await
        }
        LedgerConnection::Postgres(conn) => {
            sqlx::query_scalar(sql)
                .bind(body.as_bytes())
                .fetch_one(conn)
                .await
        }
    };
    tx.finish(result.map_err(|_| LedgerError::Read)).await
}

/// Restore historical Member and Operator announcements in a disposable Ledger.
///
/// # Errors
/// Returns a Ledger error if a Message is missing or the historical records cannot be written.
pub async fn restore_fixture_announcement(
    storage: &Storage,
    root: &str,
    child: &str,
    operator_message: &str,
) -> Result<(), LedgerError> {
    let mut tx = storage
        .begin_named_ledger_write("restore_fixture_announcement")
        .await?;
    macro_rules! restore {
        ($conn:expr) => {{
            let conn = $conn;
            let mut intents = Vec::new();
            for command in [root, child, operator_message] {
                let intent = sqlx::query_scalar::<_, String>(
                    "SELECT intent FROM azami_messages WHERE command_id = $1",
                )
                .bind(command)
                .fetch_one(&mut *conn)
                .await
                .map_err(|_| LedgerError::Read)?;
                intents.push(
                    serde_json::from_str::<serde_json::Value>(&intent)
                        .map_err(|_| LedgerError::InvalidEvent)?,
                );
            }
            let intent = serde_json::json!({
                "sender": {"Member": intents[0]["source"]},
                "digest": intents[0]["digest"],
                "recipients": [intents[0]["recipient"], intents[1]["recipient"]],
                "children": [child],
            });
            for (command, kind, intent) in [(root, 1, intent.to_string()), (child, 2, "{}".into())] {
                sqlx::query("UPDATE azami_messages SET announcement = $2, intent = $3 WHERE command_id = $1")
                    .bind(command)
                    .bind(kind)
                    .bind(intent)
                    .execute(&mut *conn)
                    .await
                    .map_err(|_| LedgerError::Write)?;
            }
            sqlx::query("UPDATE azami_ledger_events SET causation_id = $2 WHERE command_id = $1")
                .bind(child)
                .bind(format!("message:{root}"))
                .execute(&mut *conn)
                .await
                .map_err(|_| LedgerError::Write)?;
            // The Operator fixture is a single-recipient root in its recipient's Team.
            let operator_intent = serde_json::json!({
                "sender": {"Operator": "operator"},
                "digest": intents[2]["digest"],
                "recipients": [intents[2]["recipient"]],
            });
            sqlx::query(
                "UPDATE azami_messages SET announcement = 1, intent = $2,
                     source_operator = 'operator', source_team = '', source_member = ''
                 WHERE command_id = $1",
            )
            .bind(operator_message)
            .bind(operator_intent.to_string())
            .execute(&mut *conn)
            .await
            .map_err(|_| LedgerError::Write)?;
            sqlx::query(
                "UPDATE azami_ledger_events
                 SET event_type = 'operator_message_recorded', transition = '{}',
                     actor_kind = 'operator', actor_operator_id = 'operator',
                     actor_member_id = NULL, actor_role_id = NULL, actor_session_id = NULL, node_id = NULL
                 WHERE command_id = $1",
            )
                .bind(operator_message)
                .execute(conn)
                .await
                .map_err(|_| LedgerError::Write)
                .map(|_| ())
        }};
    }
    let result = async {
        match tx.connection() {
            LedgerConnection::Sqlite(conn) => restore!(conn),
            LedgerConnection::Postgres(conn) => restore!(conn),
        }
    }
    .await;
    tx.finish(result).await
}

/// Count Events and recorded Command results in a disposable Ledger.
///
/// # Errors
/// Returns a Ledger error if either count cannot be read.
pub async fn fixture_ledger_write_counts(storage: &Storage) -> Result<(i64, i64), LedgerError> {
    let mut tx = storage.begin_ledger_read().await?;
    let query = "SELECT (SELECT COUNT(*) FROM azami_ledger_events),
                        (SELECT COUNT(*) FROM azami_ledger_command_results)";
    let result = match tx.connection() {
        LedgerConnection::Sqlite(conn) => sqlx::query_as(query).fetch_one(conn).await,
        LedgerConnection::Postgres(conn) => sqlx::query_as(query).fetch_one(conn).await,
    };
    tx.finish(result.map_err(|_| LedgerError::Read)).await
}

/// Place a direct notice sender on another Node in a disposable fixture.
/// # Errors
/// Returns a Ledger error if the fixture projection cannot be updated.
pub async fn place_direct_notice_sender(
    storage: &Storage,
    team: &str,
    member: &str,
    seat: &SeatBinding,
) -> Result<(), LedgerError> {
    let mut tx = storage.begin_named_ledger_write("test_fixture").await?;
    let sql = "UPDATE azami_delivery_seats
               SET node_id = $1, pane_id = $2, session_id = $3, window_id = $4
               WHERE team_id = $5 AND member_id = $6";
    macro_rules! update {
        ($conn:expr) => {
            sqlx::query(sql)
                .bind(&seat.node_id)
                .bind(&seat.pane_id)
                .bind(&seat.session_id)
                .bind(&seat.window_id)
                .bind(team)
                .bind(member)
                .execute($conn)
                .await
                .map(|result| result.rows_affected())
        };
    }
    let changed = match tx.connection() {
        LedgerConnection::Sqlite(conn) => update!(conn),
        LedgerConnection::Postgres(conn) => update!(conn),
    };
    assert_eq!(changed.map_err(|_| LedgerError::Write)?, 1);
    tx.finish(Ok(())).await
}

/// Replace the first Event's schema version in a disposable Team and return its prior value.
///
/// # Errors
/// Returns a storage error if the Team has no Events or the update fails.
pub async fn replace_first_event_schema(
    storage: &Storage,
    team: &RunId,
    version: i64,
) -> Result<i64, LedgerError> {
    let mut tx = crate::ledger::ledger_write!(storage).await?;
    let outcome = async {
        match tx.connection() {
            LedgerConnection::Sqlite(connection) => {
                let (sequence, previous): (i64, i64) = sqlx::query_as(
                    "SELECT sequence, schema_version FROM azami_ledger_events
                     WHERE run_id = ? ORDER BY sequence LIMIT 1",
                )
                .bind(&team.0)
                .fetch_one(&mut *connection)
                .await
                .map_err(|_| LedgerError::Read)?;
                sqlx::query("UPDATE azami_ledger_events SET schema_version = ? WHERE sequence = ?")
                    .bind(version)
                    .bind(sequence)
                    .execute(connection)
                    .await
                    .map_err(|_| LedgerError::Write)?;
                Ok(previous)
            }
            LedgerConnection::Postgres(connection) => {
                let (sequence, previous): (i64, i64) = sqlx::query_as(
                    "SELECT sequence, schema_version FROM azami_ledger_events
                     WHERE run_id = $1 ORDER BY sequence LIMIT 1",
                )
                .bind(&team.0)
                .fetch_one(&mut *connection)
                .await
                .map_err(|_| LedgerError::Read)?;
                sqlx::query(
                    "UPDATE azami_ledger_events SET schema_version = $1 WHERE sequence = $2",
                )
                .bind(version)
                .bind(sequence)
                .execute(connection)
                .await
                .map_err(|_| LedgerError::Write)?;
                Ok(previous)
            }
        }
    }
    .await;
    let outcome = tx.finish(outcome).await;
    // Recorded Events never change outside fixtures, so a kept copy hides this edit.
    storage.writer_histories.forget_fixture_prefixes();
    outcome
}

/// Toggle a fault after SQLite inserts a replacement Delivery reservation.
///
/// # Errors
/// Returns a storage error if the SQLite fixture cannot change the trigger.
pub async fn reject_delivery_reoffer(storage: &Storage, reject: bool) -> Result<(), LedgerError> {
    let mut tx = crate::ledger::ledger_write!(storage).await?;
    let outcome = async {
        let LedgerConnection::Sqlite(connection) = tx.connection() else {
            return Err(LedgerError::InvalidCommand);
        };
        let statement = if reject {
            // FAIL leaves the row in the uncommitted transaction. Storage
            // must explicitly roll back before returning the recorded Task.
            "CREATE TRIGGER reject_fixture_reoffer AFTER INSERT ON azami_ledger_events
             WHEN NEW.event_id LIKE 'delivery-reoffer:%'
             BEGIN SELECT RAISE(FAIL, 'fixture rejects replacement reservation'); END"
        } else {
            "DROP TRIGGER reject_fixture_reoffer"
        };
        sqlx::query(sqlx::AssertSqlSafe(statement))
            .execute(connection)
            .await
            .map_err(|_| LedgerError::Write)?;
        Ok(())
    }
    .await;
    tx.finish(outcome).await
}

/// Reject the next SQLite Delivery input commit through a deferred foreign key.
/// # Errors
/// Returns a storage error if the disposable fixture cannot change the schema.
pub async fn reject_delivery_input_commit(
    storage: &Storage,
    reject: bool,
) -> Result<(), LedgerError> {
    let mut tx = crate::ledger::ledger_write!(storage).await?;
    let outcome = async {
        let LedgerConnection::Sqlite(connection) = tx.connection() else {
            return Err(LedgerError::InvalidCommand);
        };
        let statement = if reject {
            "CREATE TABLE fixture_input_commit_parent (id INTEGER PRIMARY KEY);
             CREATE TABLE fixture_input_commit_child (
                 id INTEGER REFERENCES fixture_input_commit_parent(id)
                     DEFERRABLE INITIALLY DEFERRED
             );
             CREATE TRIGGER reject_fixture_input_commit AFTER INSERT ON azami_ledger_events
             WHEN NEW.event_type = 'delivery_input_admitted'
             BEGIN INSERT INTO fixture_input_commit_child VALUES (1); END;"
        } else {
            "DROP TRIGGER reject_fixture_input_commit;
             DROP TABLE fixture_input_commit_child;
             DROP TABLE fixture_input_commit_parent;"
        };
        sqlx::raw_sql(statement)
            .execute(connection)
            .await
            .map_err(|_| LedgerError::Write)?;
        Ok(())
    }
    .await;
    tx.finish(outcome).await
}

/// Toggle a SQLite fault while a pending window's conversation is being attached.
///
/// # Errors
/// Returns a storage error if the fixture cannot change the trigger.
pub async fn reject_window_session_attachment(
    storage: &Storage,
    reject: bool,
) -> Result<(), LedgerError> {
    let mut tx = crate::ledger::ledger_write!(storage).await?;
    let result = async {
        let LedgerConnection::Sqlite(connection) = tx.connection() else {
            return Err(LedgerError::InvalidCommand);
        };
        let statement = if reject {
            "CREATE TRIGGER reject_fixture_window_session AFTER INSERT ON azami_ledger_events
             WHEN NEW.event_type = 'member_session_attached'
             BEGIN SELECT RAISE(FAIL, 'fixture rejects window session'); END"
        } else {
            "DROP TRIGGER reject_fixture_window_session"
        };
        sqlx::query(sqlx::AssertSqlSafe(statement))
            .execute(connection)
            .await
            .map_err(|_| LedgerError::Write)?;
        Ok(())
    }
    .await;
    tx.finish(result).await
}

/// Temporarily hide the seating projection in a disposable database fixture.
///
/// # Panics
/// Panics if the projection cannot be renamed.
pub async fn hide_fixture_seated_windows(storage: &Storage, hide: bool) {
    let mut tx = crate::ledger::ledger_write!(storage).await.unwrap();
    let statement = if hide {
        "ALTER TABLE azami_delivery_seats RENAME TO fixture_hidden_seats"
    } else {
        "ALTER TABLE fixture_hidden_seats RENAME TO azami_delivery_seats"
    };
    match tx.connection() {
        LedgerConnection::Sqlite(connection) => sqlx::query(sqlx::AssertSqlSafe(statement))
            .execute(connection)
            .await
            .map(|_| ()),
        LedgerConnection::Postgres(connection) => sqlx::query(sqlx::AssertSqlSafe(statement))
            .execute(connection)
            .await
            .map(|_| ()),
    }
    .unwrap();
    tx.finish(Ok(())).await.unwrap();
}

/// Reject pending notice removal after its Message has been written in the transaction.
///
/// # Errors
/// Returns a storage error if the disposable fixture cannot change the trigger.
pub async fn reject_pending_window_notice(
    storage: &Storage,
    reject: bool,
) -> Result<(), LedgerError> {
    let mut tx = crate::ledger::ledger_write!(storage).await?;
    let outcome = match tx.connection() {
        LedgerConnection::Sqlite(connection) => {
            let statement = if reject {
                "CREATE TRIGGER reject_fixture_window_notice
                 BEFORE DELETE ON azami_pending_window_notices
                 BEGIN SELECT RAISE(FAIL, 'fixture rejects window notice'); END"
            } else {
                "DROP TRIGGER reject_fixture_window_notice"
            };
            sqlx::raw_sql(statement)
                .execute(connection)
                .await
                .map(|_| ())
        }
        LedgerConnection::Postgres(connection) => {
            let statement = if reject {
                "CREATE FUNCTION reject_fixture_window_notice() RETURNS trigger LANGUAGE plpgsql
                 AS 'BEGIN RAISE EXCEPTION ''fixture rejects window notice''; END;';
                 CREATE TRIGGER reject_fixture_window_notice
                 BEFORE DELETE ON azami_pending_window_notices
                 FOR EACH ROW EXECUTE FUNCTION reject_fixture_window_notice();"
            } else {
                "DROP TRIGGER reject_fixture_window_notice ON azami_pending_window_notices;
                 DROP FUNCTION reject_fixture_window_notice();"
            };
            sqlx::raw_sql(statement)
                .execute(connection)
                .await
                .map(|_| ())
        }
    };
    tx.finish(outcome.map_err(|_| LedgerError::Write)).await
}

/// Inject a failure after insertion of an automatic rebind in the SQLite fixture.
pub async fn reject_fixture_observed_rebind(
    storage: &Storage,
    reject: bool,
) -> Result<(), LedgerError> {
    let mut tx = storage.begin_named_ledger_write("test_fixture").await?;
    let result = async {
        let LedgerConnection::Sqlite(connection) = tx.connection() else {
            return Err(LedgerError::InvalidCommand);
        };
        if reject {
            sqlx::query(
                "CREATE TRIGGER reject_fixture_observed_rebind BEFORE INSERT ON azami_ledger_events
                 WHEN NEW.event_type = 'member_rebound'
                 BEGIN SELECT RAISE(ABORT, 'fixture rejects window rebind'); END",
            )
            .execute(connection)
            .await
        } else {
            sqlx::query("DROP TRIGGER reject_fixture_observed_rebind")
                .execute(connection)
                .await
        }
        .map_err(|error| {
            eprintln!("could not change the window rebind fixture: {error}");
            LedgerError::Write
        })?;
        Ok(())
    }
    .await;
    tx.finish(result).await
}

/// Temporarily hide the SQLite seat projection from recovery reads.
///
/// # Errors
/// Returns a storage error if the fixture cannot rename the projection.
pub async fn hide_fixture_terminal_placements(
    storage: &Storage,
    hide: bool,
) -> Result<(), LedgerError> {
    let mut tx = storage.begin_named_ledger_write("test_fixture").await?;
    let result = async {
        let LedgerConnection::Sqlite(connection) = tx.connection() else {
            return Err(LedgerError::InvalidCommand);
        };
        let statement = if hide {
            "ALTER TABLE azami_delivery_seats RENAME TO hidden_fixture_delivery_seats"
        } else {
            "ALTER TABLE hidden_fixture_delivery_seats RENAME TO azami_delivery_seats"
        };
        sqlx::query(statement)
            .execute(connection)
            .await
            .map(|_| ())
            .map_err(|_| LedgerError::Write)
    }
    .await;
    tx.finish(result).await
}

/// Expire the fixture's reader and make its subsequent explicit retirement fail.
///
/// # Errors
/// Returns a storage error if the SQLite fixture cannot install the fault.
pub async fn expire_reader_and_reject_retirement(storage: &Storage) -> Result<(), LedgerError> {
    let mut tx = crate::ledger::ledger_write!(storage).await?;
    let outcome = async {
        let LedgerConnection::Sqlite(connection) = tx.connection() else {
            return Err(LedgerError::InvalidCommand);
        };
        let rows = sqlx::query("UPDATE azami_ledger_readers SET expires_at = 0")
            .execute(&mut *connection)
            .await
            .map_err(|_| LedgerError::Write)?
            .rows_affected();
        if rows != 1 {
            return Err(LedgerError::InvalidCommand);
        }
        sqlx::query(
            "CREATE TRIGGER reject_fixture_retirement BEFORE DELETE ON azami_ledger_readers
             BEGIN SELECT RAISE(ABORT, 'fixture rejects reader retirement'); END",
        )
        .execute(connection)
        .await
        .map_err(|_| LedgerError::Write)?;
        Ok(())
    }
    .await;
    tx.finish(outcome).await
}

/// Hold the ledger writer lock while a fixture prepares a competing operation.
///
/// # Errors
/// Returns a Ledger error if the lock cannot be acquired or released.
pub async fn with_fixture_writer_lock<T>(
    storage: &Storage,
    check: impl std::future::Future<Output = T>,
) -> Result<T, LedgerError> {
    let transaction = crate::ledger::ledger_write!(storage).await?;
    let result = check.await;
    transaction.finish(Ok(())).await?;
    Ok(result)
}

/// Inspect the committed state after initializing a fresh SQLite fixture.
///
/// # Errors
/// Returns a Ledger error if the storage is not SQLite or the state cannot be read.
pub async fn sqlite_fixture_initialized(storage: &Storage) -> Result<bool, LedgerError> {
    let crate::Pool::Sqlite(pool) = &storage.pool else {
        return Err(LedgerError::InvalidCommand);
    };
    let history: Vec<(i64, Vec<u8>, bool)> =
        sqlx::query_as("SELECT version, checksum, success FROM _sqlx_migrations ORDER BY version")
            .fetch_all(pool)
            .await
            .map_err(|_| LedgerError::Read)?;
    let mut migrations = crate::sqlite::MIGRATIONS.iter();
    let complete = history.iter().all(|(version, checksum, success)| {
        migrations.next().is_some_and(|migration| {
            *success
                && *version == migration.version
                && checksum.as_slice() == migration.checksum.as_ref()
        })
    }) && migrations.next().is_none();
    let schema: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_schema
         WHERE type = 'table' AND name IN ('azami_ledger_events', 'azami_ledger_readers', 'azami_report_content')",
    ).fetch_one(pool).await.map_err(|_| LedgerError::Read)?;
    Ok(complete && schema == 3)
}

/// A disposable Ledger file with the runtime SQLite journal policy.
pub struct SqliteFixture {
    directory: tempfile::TempDir,
    url: String,
}

impl SqliteFixture {
    /// Creates an empty private-cache WAL file. Callers choose when to migrate it.
    ///
    /// # Errors
    /// Returns a storage error if the temporary directory or SQLite file cannot open.
    pub async fn new() -> Result<Self, LedgerError> {
        let directory = std::env::var_os("AZAMI_TEST_WORKER_SQLITE_DIR")
            .map_or_else(tempfile::tempdir, tempfile::tempdir_in)
            .map_err(|_| LedgerError::Write)?;
        let path = directory.path().join("ledger.sqlite");
        create_concurrent_sqlite_fixture(&path).await?;
        Ok(Self {
            url: format!("sqlite://{}?mode=rwc", path.display()),
            directory,
        })
    }

    /// Remove this fixture after all of its database connections have closed.
    ///
    /// # Errors
    /// Returns a filesystem error if the directory could not be removed.
    pub fn close(self) -> std::io::Result<()> {
        self.directory.close()
    }

    #[must_use]
    pub fn url(&self) -> &str {
        &self.url
    }
}

/// Wait for the test's checked-out connections and close its database pool.
pub async fn close_pool(storage: &crate::Storage) {
    match &storage.pool {
        crate::Pool::Sqlite(pool) => pool.close().await,
        crate::Pool::Postgres(pool) => pool.close().await,
    }
}

/// Create a persistent SQLite fixture that allows readers to proceed during writes.
///
/// # Errors
/// Returns a storage error if the fixture cannot enter WAL journal mode or close
/// its setup connection.
pub async fn create_concurrent_sqlite_fixture(path: &std::path::Path) -> Result<(), LedgerError> {
    use sqlx::{
        Connection as _, SqliteConnection,
        sqlite::{SqliteConnectOptions, SqliteJournalMode},
    };

    let options = SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal);
    let mut connection = SqliteConnection::connect_with(&options)
        .await
        .map_err(|_| LedgerError::Write)?;
    let mode: String = sqlx::query_scalar("PRAGMA journal_mode")
        .fetch_one(&mut connection)
        .await
        .map_err(|_| LedgerError::Read)?;
    connection.close().await.map_err(|_| LedgerError::Write)?;
    if mode != "wal" {
        return Err(LedgerError::Write);
    }
    Ok(())
}

#[cfg(test)]
#[tokio::test]
async fn sqlite_fixture_reader_observes_committed_state_during_a_write() {
    use sqlx::{Connection as _, SqliteConnection, sqlite::SqliteConnectOptions};
    use std::time::Duration;

    let scratch = tempfile::tempdir().unwrap();
    for concurrent in [false, true] {
        let path = scratch.path().join(format!("ledger-{concurrent}.sqlite"));
        if concurrent {
            create_concurrent_sqlite_fixture(&path).await.unwrap();
        }
        let options = SqliteConnectOptions::new()
            .filename(&path)
            .create_if_missing(true)
            .busy_timeout(Duration::ZERO);
        let mut writer = SqliteConnection::connect_with(&options).await.unwrap();
        assert_eq!(
            sqlx::query_scalar::<_, i64>("PRAGMA synchronous")
                .fetch_one(&mut writer)
                .await
                .unwrap(),
            2,
            "the fixture keeps SQLite's FULL synchronous setting",
        );
        sqlx::query("CREATE TABLE fixture (id INTEGER PRIMARY KEY)")
            .execute(&mut writer)
            .await
            .unwrap();
        let mut reader = SqliteConnection::connect_with(&options).await.unwrap();
        // Hold the exclusive phase that a rollback-journal writer needs to commit.
        let mut transaction = writer.begin_with("BEGIN EXCLUSIVE").await.unwrap();
        sqlx::query("INSERT INTO fixture VALUES (1)")
            .execute(&mut *transaction)
            .await
            .unwrap();
        let count = sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM fixture")
            .fetch_one(&mut reader)
            .await;
        if concurrent {
            assert_eq!(count.unwrap(), 0, "the reader sees the last commit");
        } else {
            let error = count.unwrap_err();
            assert_eq!(
                error.as_database_error().unwrap().code().as_deref(),
                Some("5")
            );
        }
        transaction.commit().await.unwrap();
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM fixture")
                .fetch_one(&mut reader)
                .await
                .unwrap(),
            1,
        );
    }
}

/// Block and then reject display-name updates in a disposable SQLite fixture.
///
/// # Errors
/// Returns a Ledger error if the trigger or writer lock cannot be set up or the
/// lock cannot be released.
pub async fn with_rejected_fixture_display_name_write<T>(
    path: &std::path::Path,
    check: impl std::future::Future<Output = T>,
) -> Result<T, LedgerError> {
    use sqlx::{Connection as _, SqliteConnection, sqlite::SqliteConnectOptions};

    let options = SqliteConnectOptions::new().filename(path);
    let mut connection = SqliteConnection::connect_with(&options)
        .await
        .map_err(|_| LedgerError::Write)?;
    sqlx::query(
        "CREATE TRIGGER reject_display_name
         BEFORE UPDATE OF display_name ON azami_worker_registrations
         BEGIN SELECT RAISE(ABORT, 'fixture rejected display name write'); END",
    )
    .execute(&mut connection)
    .await
    .map_err(|_| LedgerError::Write)?;
    let transaction = connection
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(|_| LedgerError::Write)?;
    let result = check.await;
    transaction
        .rollback()
        .await
        .map_err(|_| LedgerError::Write)?;
    Ok(result)
}

/// Seed a fixed Node for tests of post-enrollment behavior. Router tests
/// that exercise registration itself use the actual enrollment transaction.
/// # Errors
/// Returns an error if the fixture cannot insert the registered Node.
pub async fn seed_enrolled_worker(
    storage: &Storage,
    node: &str,
    origin: &str,
    digest: &[u8; 32],
) -> Result<(), LedgerError> {
    let mut tx = crate::ledger::ledger_write!(storage).await?;
    let inserted = async {
        crate::code_enrollment::db::reserve(&mut tx, digest, None).await?;
        crate::workers::insert_enrolled_worker(&mut tx, node, origin, digest).await
    }
    .await;
    tx.finish(inserted).await
}

/// Seed a registered Client for tests of post-enrollment behavior.
/// # Errors
/// Returns an error if the fixture cannot insert the registered credential.
pub async fn seed_enrolled_client(
    storage: &Storage,
    client_id: &str,
    origin: &str,
    digest: &[u8; 32],
) -> Result<(), LedgerError> {
    let mut tx = crate::ledger::ledger_write!(storage).await?;
    let inserted = async {
        crate::code_enrollment::db::reserve(&mut tx, digest, None).await?;
        crate::code_enrollment::db::insert_enrolled_client(&mut tx, client_id, origin, digest).await
    }
    .await;
    tx.finish(inserted).await
}

/// Read SQLx migration versions, checksums, and success flags without migrating.
///
/// # Errors
/// Returns a Ledger error if the selected fixture has unreadable migration history.
pub async fn fixture_migration_history(
    storage: &Storage,
) -> Result<Vec<(i64, Vec<u8>, bool)>, LedgerError> {
    match &storage.pool {
        crate::Pool::Sqlite(pool) => {
            sqlx::query_as(
                "SELECT version, checksum, success FROM _sqlx_migrations ORDER BY version",
            )
            .fetch_all(pool)
            .await
        }
        crate::Pool::Postgres(pool) => {
            sqlx::query_as(
                "SELECT version, checksum, success FROM _sqlx_migrations ORDER BY version",
            )
            .fetch_all(pool)
            .await
        }
    }
    .map_err(|_| LedgerError::Read)
}

/// Read the ordered activation pairs persisted by a Server in a fixture Ledger.
///
/// # Errors
/// Returns a Ledger error if the activation rows cannot be read.
pub async fn fixture_active_event_versions(
    storage: &Storage,
) -> Result<Vec<(String, i64)>, LedgerError> {
    const SQL: &str = "SELECT event_type, schema_version
        FROM azami_ledger_active_events ORDER BY event_type, schema_version";
    match &storage.pool {
        crate::Pool::Sqlite(pool) => sqlx::query_as(SQL).fetch_all(pool).await,
        crate::Pool::Postgres(pool) => sqlx::query_as(SQL).fetch_all(pool).await,
    }
    .map_err(|_| LedgerError::Read)
}

/// Activate an Event version that no released reader supports in a disposable Ledger.
///
/// # Errors
/// Returns a Ledger error if the activation cannot be recorded.
pub async fn activate_future_event_version(storage: &Storage) -> Result<(), LedgerError> {
    const SQL: &str = "INSERT INTO azami_ledger_active_events (event_type, schema_version)
        VALUES ('future_fixture_event', 1)";
    let mut tx = crate::ledger::ledger_write!(storage).await?;
    let outcome = match tx.connection() {
        LedgerConnection::Sqlite(connection) => {
            sqlx::query(SQL).execute(connection).await.map(|_| ())
        }
        LedgerConnection::Postgres(connection) => {
            sqlx::query(SQL).execute(connection).await.map(|_| ())
        }
    }
    .map_err(|_| LedgerError::Write);
    tx.finish(outcome).await
}

/// Seed an unkeyed Event in a disposable Ledger without replaying its history.
///
/// Use this for malformed-history tests or a measured write workload
/// that intentionally omits command replay. Normal tests use a command writer.
///
/// # Errors
///
/// Returns an error if the Event is keyed or its row cannot be written.
pub async fn seed_unkeyed_event(
    storage: &Storage,
    entry: &NewLedgerEvent,
) -> Result<(), LedgerError> {
    if entry.command_id.is_some() {
        return Err(LedgerError::InvalidCommand);
    }
    let mut tx = crate::ledger::ledger_write!(storage).await?;
    let outcome = append_worker_event_in_write(&mut tx, entry).await;
    tx.finish(outcome.map(|_| ())).await
}

pub use crate::ledger::{seed_coordinator_input_abandonment, seed_unkeyed_operator_history};

/// Read state, body, and start evidence for Reports in a disposable Ledger.
///
/// # Errors
/// Returns a Ledger error if the rows cannot be read.
pub async fn fixture_direct_report_rows(
    storage: &Storage,
) -> Result<Vec<(String, String, bool)>, LedgerError> {
    let mut tx = storage.begin_ledger_read().await?;
    let sql = "SELECT d.state, r.body, d.started_ms IS NOT NULL
               FROM azami_direct_deliveries d
               JOIN azami_report_content r ON r.event_sequence = d.event_sequence
               WHERE d.kind = 'report' ORDER BY d.event_sequence";
    let rows = match tx.connection() {
        LedgerConnection::Sqlite(conn) => sqlx::query_as(sql).fetch_all(conn).await,
        LedgerConnection::Postgres(conn) => sqlx::query_as(sql).fetch_all(conn).await,
    };
    tx.finish(rows.map_err(|_| LedgerError::Read)).await
}

/// Read the states of deliveries for the two exact Message bodies in a fixture.
///
/// # Errors
/// Returns a Ledger error if the rows cannot be read.
pub async fn fixture_direct_message_states(
    storage: &Storage,
    incoming: &str,
    reply: &str,
) -> Result<Vec<String>, LedgerError> {
    let mut tx = storage.begin_ledger_read().await?;
    let sql = "SELECT d.state FROM azami_direct_deliveries d
               JOIN azami_message_bodies m ON m.sequence = d.message_sequence
               WHERE d.kind = 'message' AND m.body IN ($1, $2)";
    macro_rules! states {
        ($conn:expr) => {
            sqlx::query_scalar(sql)
                .bind(incoming.as_bytes())
                .bind(reply.as_bytes())
                .fetch_all($conn)
                .await
        };
    }
    let rows = match tx.connection() {
        LedgerConnection::Sqlite(conn) => states!(conn),
        LedgerConnection::Postgres(conn) => states!(conn),
    };
    tx.finish(rows.map_err(|_| LedgerError::Read)).await
}

/// Count durable pickup records for the exact direct Message in a fixture.
///
/// # Errors
/// Returns a Ledger error if the delivery rows cannot be read.
pub async fn fixture_direct_message_receipt_count(
    storage: &Storage,
    delivery_id: &str,
) -> Result<i64, LedgerError> {
    let mut tx = storage.begin_ledger_read().await?;
    let sql = "SELECT COUNT(*) FROM azami_direct_deliveries
               WHERE delivery_id = $1 AND kind = 'message' AND started_ms IS NOT NULL";
    let count = match tx.connection() {
        LedgerConnection::Sqlite(conn) => {
            sqlx::query_scalar(sql)
                .bind(delivery_id)
                .fetch_one(conn)
                .await
        }
        LedgerConnection::Postgres(conn) => {
            sqlx::query_scalar(sql)
                .bind(delivery_id)
                .fetch_one(conn)
                .await
        }
    };
    tx.finish(count.map_err(|_| LedgerError::Read)).await
}

/// Count the undelivered notice rows associated with a fixture Delivery.
pub async fn fixture_direct_message_notice_count(
    storage: &Storage,
    delivery_id: &str,
) -> Result<i64, LedgerError> {
    let mut tx = storage.begin_ledger_read().await?;
    let sql = "SELECT COUNT(*) FROM azami_direct_deliveries WHERE delivery_id = $1 AND kind = 'non_delivery'";
    let notice = format!("non-delivery:{delivery_id}");
    let count = match tx.connection() {
        LedgerConnection::Sqlite(conn) => {
            sqlx::query_scalar(sql).bind(notice).fetch_one(conn).await
        }
        LedgerConnection::Postgres(conn) => {
            sqlx::query_scalar(sql).bind(notice).fetch_one(conn).await
        }
    };
    tx.finish(count.map_err(|_| LedgerError::Read)).await
}

/// Keep a disposable direct refusal inside its hold despite slow fixtures.
///
/// # Errors
/// Returns a Ledger error if the fixture cannot be updated.
pub async fn hold_fixture_direct_outcome(
    storage: &Storage,
    delivery: &str,
) -> Result<(), LedgerError> {
    let mut tx = storage.begin_named_ledger_write("test_fixture").await?;
    let at = crate::ledger::database_time_ms(&mut tx)
        .await?
        .saturating_add(60_000);
    let sql = "UPDATE azami_direct_deliveries SET outcome_ms = $2 WHERE delivery_id = $1";
    macro_rules! update {
        ($conn:expr) => {
            sqlx::query(sql)
                .bind(delivery)
                .bind(at)
                .execute($conn)
                .await
                .map(|result| result.rows_affected())
        };
    }
    let result = match tx.connection() {
        LedgerConnection::Sqlite(conn) => update!(conn),
        LedgerConnection::Postgres(conn) => update!(conn),
    }
    .and_then(|rows| {
        if rows == 1 {
            Ok(())
        } else {
            Err(sqlx::Error::RowNotFound)
        }
    })
    .map_err(|_| LedgerError::Write);
    tx.finish(result).await
}

/// Move a fixture outcome before the delivery deadline without changing body retention.
/// # Errors
/// Returns a Ledger error if the delivery cannot be updated.
pub async fn age_fixture_direct_outcome(
    storage: &Storage,
    delivery: &str,
) -> Result<(), LedgerError> {
    let mut tx = storage.begin_named_ledger_write("test_fixture").await?;
    let sql = "UPDATE azami_direct_deliveries SET outcome_ms = 1 WHERE delivery_id = $1";
    let rows = match tx.connection() {
        LedgerConnection::Sqlite(conn) => sqlx::query(sql)
            .bind(delivery)
            .execute(conn)
            .await
            .map(|result| result.rows_affected()),
        LedgerConnection::Postgres(conn) => sqlx::query(sql)
            .bind(delivery)
            .execute(conn)
            .await
            .map(|result| result.rows_affected()),
    };
    tx.finish(match rows {
        Ok(1) => Ok(()),
        _ => Err(LedgerError::Write),
    })
    .await
}

/// Reject one standalone lookup of the senders owed a move notice.
#[cfg(any(test, feature = "test-fixtures"))]
pub fn fail_next_moved_sender_read(storage: &crate::Storage) {
    storage
        .fail_next_moved_sender_read
        .store(true, std::sync::atomic::Ordering::Release);
}

/// Copy a settled admission fixture, preserving its Event order and Delivery links.
pub async fn repeat_fixture_input_settlement(storage: &Storage, count: i64) {
    const SQL: &str = "WITH RECURSIVE
        ordinal(n) AS (
            SELECT CAST(1 AS BIGINT) UNION ALL SELECT n + 1 FROM ordinal WHERE n < $1
        ),
        source AS MATERIALIZED (
            SELECT * FROM azami_ledger_events WHERE event_id IN (
                'past-expiry-0', 'offer:past-expiry-0', 'delivery-command:bind:past-expiry-0',
                'delivery-input:past-expiry-0', 'historic:past-expiry-0'
            )
        )
        INSERT INTO azami_ledger_events
            (event_id, run_id, assignment_id, event_type, schema_version, occurred_at,
             source_at, actor_member_id, actor_role_id, actor_session_id, node_id,
             command_id, causation_id, transition, actor_kind, actor_operator_id)
        SELECT replace(event_id, 'past-expiry-0', 'repeat-expiry-' || n), run_id,
               assignment_id, event_type, schema_version, occurred_at, source_at,
               actor_member_id, actor_role_id, actor_session_id, node_id,
               replace(command_id, 'past-expiry-0', 'repeat-expiry-' || n),
               replace(causation_id, 'past-expiry-0', 'repeat-expiry-' || n),
               replace(transition, 'past-expiry-0', 'repeat-expiry-' || n),
               actor_kind, actor_operator_id
        FROM ordinal CROSS JOIN source ORDER BY n, sequence";
    let mut transaction = storage
        .begin_named_ledger_write("repeat_fixture_input_settlement")
        .await
        .unwrap();
    let inserted = match transaction.connection() {
        LedgerConnection::Sqlite(conn) => sqlx::query(SQL)
            .bind(count)
            .execute(conn)
            .await
            .unwrap()
            .rows_affected(),
        LedgerConnection::Postgres(conn) => sqlx::query(SQL)
            .bind(count)
            .execute(conn)
            .await
            .unwrap()
            .rows_affected(),
    };
    assert_eq!(inserted, u64::try_from(count * 5).unwrap());
    transaction.finish(Ok(())).await.unwrap();
}

/// Insert unreadable input Events from a different Team.
pub async fn seed_unreadable_input_admission(storage: &Storage) {
    const INSERT: &str = "INSERT INTO azami_ledger_events
        (event_id, run_id, event_type, schema_version, occurred_at, transition)
        VALUES
        ('delivery-input:unreadable', 'unreadable', 'delivery_input_admitted', 1, 1, '{}'),
        ('unreadable-receipt', 'unreadable', 'delivery_receipt_recorded', 1, 2, 'invalid JSON')";
    let mut transaction = storage
        .begin_named_ledger_write("seed_unreadable_input_admission")
        .await
        .unwrap();
    match transaction.connection() {
        LedgerConnection::Sqlite(conn) => sqlx::query(INSERT)
            .execute(conn)
            .await
            .unwrap()
            .rows_affected(),
        LedgerConnection::Postgres(conn) => sqlx::query(INSERT)
            .execute(conn)
            .await
            .unwrap()
            .rows_affected(),
    };
    transaction.finish(Ok(())).await.unwrap();
}

/// Insert a readable admission whose Team history cannot be replayed.
pub async fn seed_input_admission_with_unreadable_history(storage: &Storage) {
    const INSERT: &str = "INSERT INTO azami_ledger_events
        (event_id, run_id, event_type, schema_version, occurred_at, transition)
        VALUES
        ('unreadable-start', 'unreadable-history', 'run_started', 999, 0, '{}'),
        ('delivery-input:unreadable-history', 'unreadable-history',
         'delivery_input_admitted', 1, 1,
         '{\"delivery_input_admitted\":{\"delivery_id\":\"unreadable-history\",
         \"generation\":\"before\",\"expected_session_id\":\"session\",
         \"bind_event_id\":\"binding\",\"abandon_after_ms\":1000}}')";
    let mut transaction = storage
        .begin_named_ledger_write("seed_unreadable_input_history")
        .await
        .unwrap();
    match transaction.connection() {
        LedgerConnection::Sqlite(conn) => {
            sqlx::query(INSERT).execute(conn).await.unwrap();
        }
        LedgerConnection::Postgres(conn) => {
            sqlx::query(INSERT).execute(conn).await.unwrap();
        }
    }
    transaction.finish(Ok(())).await.unwrap();
}
