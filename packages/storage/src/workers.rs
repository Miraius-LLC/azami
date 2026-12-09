//! Durable Worker registrations and one-time pairing links.

use sqlx::SqliteExecutor;

use crate::{Pool, Storage};

const AUTHENTICATE_WORKER: &str = "SELECT node_id FROM azami_worker_registrations
    WHERE origin = $1 AND worker_digest = $2 AND NOT revoked";

pub(super) async fn authenticate_sqlite<'c>(
    executor: impl SqliteExecutor<'c>,
    origin: &str,
    worker_digest: &[u8; 32],
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar(AUTHENTICATE_WORKER)
        .bind(origin)
        .bind(worker_digest.as_slice())
        .fetch_optional(executor)
        .await
}

/// A redacted failure to access durable Worker registrations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkerRegistryError;

impl std::fmt::Display for WorkerRegistryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Could not access Worker registrations.")
    }
}

impl std::error::Error for WorkerRegistryError {}

/// Result of trying to consume a Worker-scoped pairing link.
#[derive(Debug, PartialEq, Eq)]
pub enum WorkerPairingOutcome {
    Enrolled(String),
    Invalid,
    Expired,
    Revoked,
}

macro_rules! query_worker_registry {
    ($storage:expr, |$pool:ident| $query:expr) => {
        match &$storage.pool {
            Pool::Postgres($pool) => $query.await,
            Pool::Sqlite($pool) => $query.await,
        }
        .map_err(|_| WorkerRegistryError)
    };
}

impl Storage {
    /// Store a pairing link digest for a Node. Returns false if the Node already exists.
    ///
    /// # Errors
    /// Returns an error if the registration cannot be written.
    pub async fn create_worker_pairing(
        &self,
        node_id: &str,
        origin: &str,
        pairing_digest: &[u8; 32],
        expires_at_ms: i64,
    ) -> Result<bool, WorkerRegistryError> {
        Ok(
            query_worker_registry!(self, |pool| sqlx::query_scalar::<_, String>(
                "INSERT INTO azami_worker_registrations
                (node_id, origin, pairing_digest, pairing_expires_at_ms)
             VALUES ($1, $2, $3, $4) ON CONFLICT (node_id) DO NOTHING
             RETURNING node_id",
            )
            .bind(node_id)
            .bind(origin)
            .bind(pairing_digest.as_slice())
            .bind(expires_at_ms)
            .fetch_optional(pool))?
            .is_some(),
        )
    }

    /// Consume a valid link and bind its Node to the new Worker credential digest.
    ///
    /// # Errors
    /// Returns an error if the registration cannot be updated.
    pub async fn redeem_worker_pairing(
        &self,
        origin: &str,
        pairing_digest: &[u8; 32],
        worker_digest: &[u8; 32],
        now_ms: i64,
    ) -> Result<WorkerPairingOutcome, WorkerRegistryError> {
        let node = query_worker_registry!(self, |pool| sqlx::query_scalar(
            "UPDATE azami_worker_registrations
             SET worker_digest = $1, pairing_digest = NULL
             WHERE origin = $2 AND pairing_digest = $3 AND pairing_expires_at_ms > $4
                 AND NOT revoked
             RETURNING node_id",
        )
        .bind(worker_digest.as_slice())
        .bind(origin)
        .bind(pairing_digest.as_slice())
        .bind(now_ms)
        .fetch_optional(pool))?;
        if let Some(node) = node {
            return Ok(WorkerPairingOutcome::Enrolled(node));
        }

        let reason = query_worker_registry!(self, |pool| sqlx::query_scalar::<_, i32>(
            "SELECT CASE WHEN revoked THEN 1 WHEN pairing_expires_at_ms <= $3 THEN 2 ELSE 0 END
             FROM azami_worker_registrations WHERE origin = $1 AND pairing_digest = $2",
        )
        .bind(origin)
        .bind(pairing_digest.as_slice())
        .bind(now_ms)
        .fetch_optional(pool))?;
        Ok(match reason {
            Some(1) => WorkerPairingOutcome::Revoked,
            Some(2) => WorkerPairingOutcome::Expired,
            _ => WorkerPairingOutcome::Invalid,
        })
    }

    /// Find the authenticating Node for a credential digest on this origin.
    ///
    /// # Errors
    /// Returns an error if the registration cannot be read.
    pub async fn authenticate_worker(
        &self,
        origin: &str,
        worker_digest: &[u8; 32],
    ) -> Result<Option<String>, WorkerRegistryError> {
        match &self.pool {
            Pool::Sqlite(pool) => authenticate_sqlite(pool, origin, worker_digest).await,
            Pool::Postgres(pool) => {
                sqlx::query_scalar(AUTHENTICATE_WORKER)
                    .bind(origin)
                    .bind(worker_digest.as_slice())
                    .fetch_optional(pool)
                    .await
            }
        }
        .map_err(|_| WorkerRegistryError)
    }

    /// Revoke an issued credential or an unredeemed pairing link.
    ///
    /// # Errors
    /// Returns an error if the registration cannot be updated.
    pub async fn revoke_worker_registration(
        &self,
        node_id: &str,
    ) -> Result<bool, WorkerRegistryError> {
        Ok(
            query_worker_registry!(self, |pool| sqlx::query_scalar::<_, String>(
                "UPDATE azami_worker_registrations
             SET revoked = TRUE, worker_digest = NULL
             WHERE node_id = $1 AND NOT revoked
             RETURNING node_id",
            )
            .bind(node_id)
            .fetch_optional(pool))?
            .is_some(),
        )
    }
}
