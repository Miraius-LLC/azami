//! Build a bounded historical projection for Task reference lookups.
use super::*;

const BACKFILL_BATCH: i64 = 512;

macro_rules! query {
    ($transaction:expr, |$conn:ident| $query:expr, $error:expr) => {
        match $transaction.connection() {
            LedgerConnection::Sqlite($conn) => $query.await,
            LedgerConnection::Postgres($conn) => $query.await,
        }
        .map_err(|_| $error)
    };
}

async fn position(tx: &mut LedgerTransaction) -> Result<(i64, i64), LedgerError> {
    query!(
        tx,
        |conn| sqlx::query_as(
            "SELECT indexed_sequence, target_sequence FROM azami_task_reference_backfill
             WHERE singleton = 1"
        )
        .fetch_one(conn),
        LedgerError::Read
    )
}

impl Storage {
    /// Check the reference and its recipient seat in a read-only snapshot.
    ///
    /// # Errors
    /// Returns a storage failure. The caller can still use full commands.
    pub async fn task_delivery_reference(
        &self,
        team: &RunId,
        task: &TaskId,
        member: &MemberId,
        destination: &SeatBinding,
    ) -> Result<Option<azami_formation::ShortReference>, LedgerError> {
        let Some(reference) = azami_formation::ShortReference::from_task_id(&task.0) else {
            return Ok(None);
        };
        let mut tx = self.begin_ledger_read().await?;
        let result = async {
            let matches = member_entry::task_reference_candidates(&mut tx.0, reference).await?;
            if !matches!(matches.as_slice(), [(id, run)] if id == &task.0 && run == &team.0) {
                return Ok(None);
            }
            recipient_has_unique_team(&mut tx.0, destination, team, member)
                .await
                .map(|unique| unique.then_some(reference))
        }
        .await;
        tx.finish(result).await
    }

    /// Copy one small batch of historical Task identities after startup.
    ///
    /// New Task events are indexed by the migration's insert trigger. The
    /// cursor and copied rows commit together under the normal writer fence.
    /// Returns true once all historical identities are available.
    ///
    /// # Errors
    /// Returns a storage failure. The last committed cursor remains usable.
    pub async fn advance_task_reference_backfill(&self) -> Result<bool, LedgerError> {
        let mut read = self.begin_ledger_read().await?;
        let current = position(&mut read.0).await;
        let (indexed, target) = read.finish(current).await?;
        if indexed >= target {
            return Ok(true);
        }
        let mut writer = self.begin_ledger_write().await?;
        let result = async {
            let (indexed, target) = position(&mut writer.0).await?;
            if indexed >= target {
                return Ok(true);
            }
            let next: Option<i64> = query!(
                writer,
                |conn| sqlx::query_scalar(
                    "SELECT MAX(sequence) FROM (
                        SELECT sequence FROM azami_ledger_events
                        WHERE sequence > $1 AND sequence <= $2
                        ORDER BY sequence LIMIT $3
                     ) AS batch"
                )
                .bind(indexed)
                .bind(target)
                .bind(BACKFILL_BATCH)
                .fetch_one(conn),
                LedgerError::Read
            )?;
            let next = next.unwrap_or(target);
            query!(
                writer,
                |conn| async {
                    sqlx::query(
                        "INSERT INTO azami_task_references (task_id, run_id)
                     SELECT assignment_id, run_id FROM azami_ledger_events
                     WHERE sequence > $1 AND sequence <= $2
                       AND event_type = 'assignment_issued' AND assignment_id IS NOT NULL
                     ON CONFLICT DO NOTHING",
                    )
                    .bind(indexed)
                    .bind(next)
                    .execute(conn)
                    .await
                    .map(drop)
                },
                LedgerError::Write
            )?;
            query!(
                writer,
                |conn| async {
                    sqlx::query(
                        "UPDATE azami_task_reference_backfill SET indexed_sequence = $1
                     WHERE singleton = 1",
                    )
                    .bind(next)
                    .execute(conn)
                    .await
                    .map(drop)
                },
                LedgerError::Write
            )?;
            Ok(next >= target)
        }
        .await;
        writer.finish(result).await
    }
}
