//! Version 2 report payloads and separately retained report text.

use std::{
    collections::BTreeMap,
    time::{SystemTime, UNIX_EPOCH},
};

use azami_formation::{RunId, RunTransition, message::MessageEndpoint};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::{
    LedgerConnection, LedgerError, NewLedgerEvent,
    messages::{DELIVERY_BODY_EXPIRED, direct::register_non_delivery},
    v1, write_secrets,
};
use crate::Storage;

#[cfg(test)]
mod tests;

pub(super) const KIND: &str = "assignment_reported";
pub(super) const VERSION: i64 = 2;
pub(super) const MAX_BODY_BYTES: usize = 64 * 1024;
pub(super) const REPORT_RETENTION_MS: i64 = 30 * 24 * 60 * 60 * 1_000;
const REPORT_PURGE_BATCH_SIZE: i64 = 256;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Payload {
    facts: Value,
    body_sha256: String,
}

pub(super) struct ReportContent<'a> {
    body: &'a str,
    digest: String,
}

impl<'a> ReportContent<'a> {
    pub(super) fn new(entry: &NewLedgerEvent, body: &'a str) -> Result<Self, LedgerError> {
        if body.len() > MAX_BODY_BYTES {
            return Err(LedgerError::ReportBodyTooLarge);
        }
        let encoded = serde_json::to_string(body).map_err(|_| LedgerError::Write)?;
        write_secrets::validate(entry, [None; 4], &encoded)?;
        Ok(Self {
            body,
            digest: hex::encode(Sha256::digest(body.as_bytes())),
        })
    }

    pub(super) fn digest(&self) -> &str {
        &self.digest
    }

    pub(super) fn validate_for_insert(&self) -> Result<(), LedgerError> {
        if self.body.contains('\0') {
            return Err(LedgerError::InvalidCommand);
        }
        Ok(())
    }

    pub(super) fn encode(&self, facts: &str) -> Result<String, LedgerError> {
        let facts = serde_json::from_str(facts).map_err(|_| LedgerError::Write)?;
        serde_json::to_string(&Payload {
            facts,
            body_sha256: self.digest.clone(),
        })
        .map_err(|_| LedgerError::Write)
    }

    pub(super) async fn insert_in_connection(
        &self,
        connection: LedgerConnection<'_>,
        event_sequence: i64,
    ) -> Result<(), LedgerError> {
        let result = match connection {
            LedgerConnection::Sqlite(connection) => sqlx::query(
                "INSERT INTO azami_report_content
                 (event_sequence, body, redaction_state, retention_class)
                 VALUES (?, ?, 'screened', 'report')",
            )
            .bind(event_sequence)
            .bind(self.body)
            .execute(connection)
            .await
            .map(|_| ()),
            LedgerConnection::Postgres(connection) => sqlx::query(
                "INSERT INTO azami_report_content
                 (event_sequence, body, redaction_state, retention_class)
                 VALUES ($1, $2, 'screened', 'report')",
            )
            .bind(event_sequence)
            .bind(self.body)
            .execute(connection)
            .await
            .map(|_| ()),
        };
        result.map_err(|_| LedgerError::Write)
    }
}

pub(super) fn decode(payload: &str) -> Result<(RunTransition, String), LedgerError> {
    let payload: Payload = serde_json::from_str(payload).map_err(|_| LedgerError::InvalidEvent)?;
    if !valid_digest(&payload.body_sha256) {
        return Err(LedgerError::InvalidEvent);
    }
    let transition =
        v1::decode_report_facts(payload.facts).map_err(|_| LedgerError::InvalidEvent)?;
    if !matches!(transition, RunTransition::RecordReport { .. }) {
        return Err(LedgerError::InvalidEvent);
    }
    Ok((transition, payload.body_sha256))
}

fn valid_digest(digest: &str) -> bool {
    digest.len() == 64
        && digest
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

impl Storage {
    /// Fetch available report bodies for a Run and a page of Event sequences.
    ///
    /// The application must authorize the caller before requesting content.
    /// Legacy and expired bodies are absent from the result.
    ///
    /// # Errors
    /// Returns a typed error if the ledger cannot serve the content.
    pub async fn read_report_bodies(
        &self,
        run: &RunId,
        sequences: &[i64],
    ) -> Result<BTreeMap<i64, String>, LedgerError> {
        if sequences.is_empty() {
            return Ok(BTreeMap::new());
        }
        let mut transaction = self.begin_ledger_read().await?;
        let result = async {
            let cutoff = retention_cutoff().ok_or(LedgerError::Read)?;
            read_bodies(transaction.connection(), run, sequences, cutoff).await
        }
        .await;
        transaction
            .finish(result)
            .await
            .map_err(|_| LedgerError::Read)
    }

    /// Delete one bounded batch of expired report bodies, preserving ledger Events.
    ///
    /// # Errors
    /// Returns a typed error if the clock is unavailable or the batch cannot commit.
    pub async fn purge_expired_report_bodies(&self) -> Result<u64, LedgerError> {
        self.purge_expired_report_bodies_dispatching(|_| {}).await
    }

    /// Delete one batch and wake the senders after their expiry notices commit.
    ///
    /// # Errors
    /// Returns a typed error if the clock is unavailable or the batch cannot commit.
    pub async fn purge_expired_report_bodies_dispatching(
        &self,
        dispatch: impl FnOnce(Vec<MessageEndpoint>) + Send,
    ) -> Result<u64, LedgerError> {
        const BATCH: &str = "SELECT content.event_sequence FROM azami_report_content AS content
            JOIN azami_ledger_events AS event ON event.sequence = content.event_sequence
            WHERE content.retention_class = 'report' AND event.event_type = $1
              AND event.schema_version = $2 AND event.occurred_at <= $3
            ORDER BY content.event_sequence LIMIT $4";
        let select = format!(
            "WITH batch AS ({BATCH})
             SELECT event.transition FROM batch
             JOIN azami_ledger_events event ON event.sequence = batch.event_sequence"
        );
        let delete = format!("DELETE FROM azami_report_content WHERE event_sequence IN ({BATCH})");

        let mut transaction = crate::ledger::ledger_write!(self).await?;
        let result = async {
            let cutoff = retention_cutoff().ok_or(LedgerError::Write)?;
            macro_rules! bind_batch {
                ($query:expr) => {
                    $query
                        .bind(KIND)
                        .bind(VERSION)
                        .bind(cutoff)
                        .bind(REPORT_PURGE_BATCH_SIZE)
                };
            }
            let expired = match transaction.connection() {
                LedgerConnection::Sqlite(connection) => {
                    bind_batch!(sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(
                        select.as_str()
                    )))
                    .fetch_all(connection)
                    .await
                }
                LedgerConnection::Postgres(connection) => {
                    bind_batch!(sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(
                        select.as_str()
                    )))
                    .fetch_all(connection)
                    .await
                }
            }
            .map_err(|_| LedgerError::Write)?;
            let mut senders = Vec::new();
            for event in expired {
                let (RunTransition::RecordReport { report, .. }, _) = decode(&event)? else {
                    return Err(LedgerError::InvalidEvent);
                };
                let delivery = format!("delivery:{}", report.id.0);
                if let Some(sender) =
                    register_non_delivery(&mut transaction, &delivery, DELIVERY_BODY_EXPIRED)
                        .await
                        .map_err(|_| LedgerError::Write)?
                {
                    senders.push(sender);
                }
            }
            let deleted = match transaction.connection() {
                LedgerConnection::Sqlite(connection) => {
                    bind_batch!(sqlx::query(sqlx::AssertSqlSafe(delete.as_str())))
                        .execute(connection)
                        .await
                        .map(|result| result.rows_affected())
                }
                LedgerConnection::Postgres(connection) => {
                    bind_batch!(sqlx::query(sqlx::AssertSqlSafe(delete.as_str())))
                        .execute(connection)
                        .await
                        .map(|result| result.rows_affected())
                }
            }
            .map_err(|_| LedgerError::Write)?;
            Ok((deleted, senders))
        }
        .await;
        let (deleted, senders) = transaction.finish(result).await?;
        dispatch(senders);
        Ok(deleted)
    }
}

pub(super) fn retention_cutoff() -> Option<i64> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?;
    Some(i64::try_from(now.as_millis()).ok()? - REPORT_RETENTION_MS)
}

pub(super) async fn read_bodies(
    connection: LedgerConnection<'_>,
    run: &RunId,
    sequences: &[i64],
    cutoff: i64,
) -> Result<BTreeMap<i64, String>, LedgerError> {
    let rows: Vec<(i64, String)> = match connection {
        LedgerConnection::Sqlite(connection) => {
            let sequences = serde_json::to_string(sequences).map_err(|_| LedgerError::Read)?;
            sqlx::query_as(
                "SELECT event.sequence, content.body
                 FROM json_each(?) AS wanted
                 JOIN azami_ledger_events AS event ON event.sequence = wanted.value
                 JOIN azami_report_content AS content ON content.event_sequence = event.sequence
                 WHERE event.run_id = ? AND event.event_type = ? AND event.schema_version = ?
                   AND content.retention_class = 'report' AND event.occurred_at > ?",
            )
            .bind(sequences)
            .bind(&run.0)
            .bind(KIND)
            .bind(VERSION)
            .bind(cutoff)
            .fetch_all(connection)
            .await
        }
        LedgerConnection::Postgres(connection) => {
            sqlx::query_as(
                "SELECT event.sequence, content.body
             FROM azami_ledger_events AS event
             JOIN azami_report_content AS content ON content.event_sequence = event.sequence
             WHERE event.run_id = $1 AND event.event_type = $2 AND event.schema_version = $3
             AND content.retention_class = 'report' AND event.sequence = ANY($4)
             AND event.occurred_at > $5",
            )
            .bind(&run.0)
            .bind(KIND)
            .bind(VERSION)
            .bind(sequences)
            .bind(cutoff)
            .fetch_all(connection)
            .await
        }
    }
    .map_err(|_| LedgerError::Read)?;
    Ok(rows.into_iter().collect())
}
