//! Fault injection for disposable storage fixtures.

use crate::{LedgerError, Storage, ledger::LedgerConnection};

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
