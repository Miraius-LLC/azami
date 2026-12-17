//! Fault injection for disposable storage fixtures.

use azami_formation::RunId;

use crate::{LedgerError, Storage, ledger::LedgerConnection};

/// Expire a fixture reference and return its Command ID after the production sweep.
///
/// # Errors
/// Returns a ledger error if cleanup does not erase the saved candidate.
pub async fn expire_and_sweep_rebind_reference(
    storage: &Storage,
    reference: &str,
) -> Result<Option<String>, LedgerError> {
    let mut tx = storage.begin_ledger_write().await?;
    let outcome = async {
        let expire = "UPDATE azami_rebind_references SET expires_ms = 0 WHERE reference = $1";
        let read = "SELECT target, command_id FROM azami_rebind_references WHERE reference = $1";
        match tx.connection() {
            LedgerConnection::Sqlite(conn) => sqlx::query(expire)
                .bind(reference)
                .execute(conn)
                .await
                .map(|result| result.rows_affected()),
            LedgerConnection::Postgres(conn) => sqlx::query(expire)
                .bind(reference)
                .execute(conn)
                .await
                .map(|result| result.rows_affected()),
        }
        .map_err(|_| LedgerError::Write)?;
        let now = crate::ledger::database_time_ms(&mut tx).await?;
        crate::ledger::rebind::sweep_rebind_references(&mut tx, now).await?;
        let (target, command): (Option<String>, Option<String>) = match tx.connection() {
            LedgerConnection::Sqlite(conn) => {
                sqlx::query_as(read).bind(reference).fetch_one(conn).await
            }
            LedgerConnection::Postgres(conn) => {
                sqlx::query_as(read).bind(reference).fetch_one(conn).await
            }
        }
        .map_err(|_| LedgerError::Read)?;
        if target.is_some() {
            return Err(LedgerError::InvalidEvent);
        }
        Ok(command)
    }
    .await;
    tx.finish(outcome).await
}

/// Fill all but one global notice slot in a disposable SQLite test Ledger.
///
/// # Errors
/// Requires a SQLite fixture with an existing Event and writable notice tables.
pub async fn fill_fixture_notice_capacity(storage: &Storage) -> Result<(), LedgerError> {
    let mut tx = storage.begin_ledger_write().await?;
    let result = async {
        let deadline = crate::ledger::database_time_ms(&mut tx).await?.saturating_add(300_000);
        let LedgerConnection::Sqlite(conn) = tx.connection() else {
            return Err(LedgerError::InvalidCommand);
        };
        let inserted = sqlx::query(
            "WITH RECURSIVE slots(n) AS (
                 VALUES (1) UNION ALL SELECT n + 1 FROM slots WHERE n < 255
             )
             INSERT INTO azami_ledger_command_results (command_id, run_id, first_sequence, last_sequence)
             SELECT 'capacity-fixture-' || slots.n, event.run_id, event.sequence, event.sequence
             FROM slots CROSS JOIN (
                 SELECT run_id, sequence FROM azami_ledger_events ORDER BY sequence LIMIT 1
             ) event",
        )
        .execute(&mut *conn)
        .await
        .map_err(|_| LedgerError::Write)?;
        if inserted.rows_affected() != 255 {
            return Err(LedgerError::InvalidEvent);
        }
        sqlx::query(
            "INSERT INTO azami_message_notices
                 (command_id, delivery_id, team_id, member_id, node_id, deadline_ms, state)
             SELECT command_id, 'delivery:' || command_id, run_id, command_id,
                    'capacity-fixture-node', $1, 'pending'
             FROM azami_ledger_command_results WHERE command_id LIKE 'capacity-fixture-%'",
        )
        .bind(deadline)
        .execute(conn)
        .await
        .map(|_| ())
        .map_err(|_| LedgerError::Write)
    }
    .await;
    tx.finish(result).await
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
    let mut tx = storage.begin_ledger_write().await?;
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
    tx.finish(outcome).await
}

/// Toggle a fault after SQLite inserts a replacement Delivery reservation.
///
/// # Errors
/// Returns a storage error if the SQLite fixture cannot change the trigger.
pub async fn reject_delivery_reoffer(storage: &Storage, reject: bool) -> Result<(), LedgerError> {
    let mut tx = storage.begin_ledger_write().await?;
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

/// Expire the fixture's reader and make its subsequent explicit retirement fail.
///
/// # Errors
/// Returns a storage error if the SQLite fixture cannot install the fault.
pub async fn expire_reader_and_reject_retirement(storage: &Storage) -> Result<(), LedgerError> {
    let mut tx = storage.begin_ledger_write().await?;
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

/// Create a persistent SQLite fixture that allows readers to proceed during writes.
/// Production uses SQLite's default journal; the difference is tracked in `docs/experiments/decisions/sqlite-wal-and-normal-synchronous.md`.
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
