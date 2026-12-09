//! Version 2 report payloads and separately retained report text.

use std::collections::BTreeMap;

use azami_formation::{RunId, RunTransition};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{Sqlite, SqlitePool, Transaction};

use super::{LedgerError, NewLedgerEvent, v1, write_secrets};
use crate::{Backend, Pool, Storage};

pub(super) const KIND: &str = "assignment_reported";
pub(super) const VERSION: i64 = 2;
pub(super) const MAX_BODY_BYTES: usize = 64 * 1024;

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

    pub(super) fn encode(&self, facts: &str) -> Result<String, LedgerError> {
        let facts = serde_json::from_str(facts).map_err(|_| LedgerError::Write)?;
        serde_json::to_string(&Payload {
            facts,
            body_sha256: self.digest.clone(),
        })
        .map_err(|_| LedgerError::Write)
    }

    pub(super) async fn insert(
        &self,
        transaction: &mut Transaction<'_, Sqlite>,
        event_sequence: i64,
    ) -> Result<(), LedgerError> {
        sqlx::query(
            "INSERT INTO azami_report_content (event_sequence, body, redaction_state, retention_class)
             VALUES (?, ?, 'screened', 'report')",
        )
        .bind(event_sequence)
        .bind(self.body)
        .execute(&mut **transaction)
        .await
        .map_err(|_| LedgerError::Write)?;
        Ok(())
    }
}

pub(super) fn decode(payload: &str) -> Result<(RunTransition, String), LedgerError> {
    let payload: Payload = serde_json::from_str(payload).map_err(|_| LedgerError::InvalidEvent)?;
    if payload.body_sha256.len() != 64
        || !payload
            .body_sha256
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err(LedgerError::InvalidEvent);
    }
    let facts = serde_json::to_string(&payload.facts).map_err(|_| LedgerError::InvalidEvent)?;
    let transition = v1::decode(&facts).map_err(|_| LedgerError::InvalidEvent)?;
    if !matches!(transition, RunTransition::RecordReport { .. }) {
        return Err(LedgerError::InvalidEvent);
    }
    Ok((transition, payload.body_sha256))
}

impl Storage {
    /// Fetch available report bodies for a Run and a page of Event sequences.
    ///
    /// The application must authorize the caller before requesting content.
    /// Legacy and expired bodies are absent from the result.
    ///
    /// # Errors
    /// Returns a typed error if the backend or ledger cannot serve the content.
    pub async fn read_report_bodies(
        &self,
        run: &RunId,
        sequences: &[i64],
    ) -> Result<BTreeMap<i64, String>, LedgerError> {
        let Pool::Sqlite(pool) = &self.pool else {
            return Err(LedgerError::UnsupportedBackend(Backend::Postgres));
        };
        read_bodies(pool, run, sequences).await
    }
}

async fn read_bodies(
    pool: &SqlitePool,
    run: &RunId,
    sequences: &[i64],
) -> Result<BTreeMap<i64, String>, LedgerError> {
    if sequences.is_empty() {
        return Ok(BTreeMap::new());
    }
    let sequences = serde_json::to_string(sequences).map_err(|_| LedgerError::Read)?;
    let rows: Vec<(i64, String)> = sqlx::query_as(
        "SELECT event.sequence, content.body
         FROM json_each(?) AS wanted
         JOIN azami_ledger_events AS event ON event.sequence = wanted.value
         JOIN azami_report_content AS content ON content.event_sequence = event.sequence
         WHERE event.run_id = ? AND event.event_type = ? AND event.schema_version = ?",
    )
    .bind(sequences)
    .bind(&run.0)
    .bind(KIND)
    .bind(VERSION)
    .fetch_all(pool)
    .await
    .map_err(|_| LedgerError::Read)?;
    Ok(rows.into_iter().collect())
}
