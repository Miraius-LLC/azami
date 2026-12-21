//! Durable Worker registrations and one-time pairing links.

use std::time::Duration;

use crate::{
    Pool, Storage,
    ledger::{LedgerConnection, LedgerError, LedgerWriteTx, database_time_ms},
};

const AUTHENTICATE_WORKER: &str = "SELECT node_id FROM azami_worker_registrations
    WHERE origin = $1 AND worker_digest = $2 AND NOT revoked";

macro_rules! query_worker_connection {
    ($connection:expr, |$executor:ident| $query:expr) => {
        match $connection {
            LedgerConnection::Sqlite($executor) => $query.await,
            LedgerConnection::Postgres($executor) => $query.await,
        }
    };
}

pub(super) async fn active_enrolled_node(
    connection: LedgerConnection<'_>,
    origin: Option<&str>,
    node: &str,
) -> Result<bool, LedgerError> {
    let registered = query_worker_connection!(connection, |connection| {
        sqlx::query_scalar::<_, String>(
            "SELECT node_id FROM azami_worker_registrations
             WHERE ($1 IS NULL OR origin = $1) AND node_id = $2
               AND worker_digest IS NOT NULL AND NOT revoked",
        )
        .bind(origin)
        .bind(node)
        .fetch_optional(connection)
    })
    .map_err(|_| LedgerError::Read)?;
    Ok(registered.is_some())
}

pub(super) async fn require_worker(
    transaction: &mut LedgerWriteTx,
    node: &str,
    origin: &str,
    digest: &[u8; 32],
) -> Result<(), LedgerError> {
    require_worker_on_connection(transaction.connection(), node, origin, digest).await
}

pub(super) async fn require_worker_on_connection(
    connection: LedgerConnection<'_>,
    node: &str,
    origin: &str,
    digest: &[u8; 32],
) -> Result<(), LedgerError> {
    let authenticated = query_worker_connection!(connection, |connection| {
        sqlx::query_scalar::<_, String>(AUTHENTICATE_WORKER)
            .bind(origin)
            .bind(digest.as_slice())
            .fetch_optional(connection)
    })
    .map_err(|_| LedgerError::Read)?;
    if authenticated.as_deref() != Some(node) {
        return Err(LedgerError::WorkerCredentialRejected);
    }
    Ok(())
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
    /// Store a pairing link digest with a lifetime measured from the database
    /// clock after acquiring the writer lock. Returns false if the Node exists.
    ///
    /// # Errors
    /// Returns an error if the registration cannot be written.
    pub async fn create_worker_pairing(
        &self,
        node_id: &str,
        origin: &str,
        pairing_digest: &[u8; 32],
        lifetime: Duration,
    ) -> Result<bool, WorkerRegistryError> {
        self.create_worker_pairing_with_authority(node_id, origin, pairing_digest, lifetime, None)
            .await
    }

    /// Create a legacy link under the deployment authority's current registry generation.
    pub async fn create_worker_pairing_with_authority(
        &self,
        node_id: &str,
        origin: &str,
        pairing_digest: &[u8; 32],
        lifetime: Duration,
        authority: Option<&[u8; 32]>,
    ) -> Result<bool, WorkerRegistryError> {
        let lifetime_ms = i64::try_from(lifetime.as_millis()).map_err(|_| WorkerRegistryError)?;
        let mut transaction = crate::ledger::ledger_write!(self)
            .await
            .map_err(|_| WorkerRegistryError)?;
        let result = async {
            if let Some(authority) = authority {
                check_legacy_worker_authority(&mut transaction, authority).await?;
            }
            let expires_at_ms = database_time_ms(&mut transaction)
                .await?
                .checked_add(lifetime_ms)
                .ok_or(LedgerError::Write)?;
            query_worker_connection!(transaction.connection(), |connection| {
                sqlx::query_scalar::<_, String>(
                    "INSERT INTO azami_worker_registrations
                    (node_id, origin, pairing_digest, pairing_expires_at_ms)
                     VALUES ($1, $2, $3, $4) ON CONFLICT (node_id) DO NOTHING
                     RETURNING node_id",
                )
                .bind(node_id)
                .bind(origin)
                .bind(pairing_digest.as_slice())
                .bind(expires_at_ms)
                .fetch_optional(connection)
            })
            .map(|node| node.is_some())
            .map_err(|_| LedgerError::Write)
        }
        .await;
        transaction
            .finish(result)
            .await
            .map_err(|_| WorkerRegistryError)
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
    ) -> Result<WorkerPairingOutcome, WorkerRegistryError> {
        let mut transaction = crate::ledger::ledger_write!(self)
            .await
            .map_err(|_| WorkerRegistryError)?;
        let result = async {
            let now_ms = database_time_ms(&mut transaction).await?;
            let control = crate::code_enrollment::db::control(&mut transaction).await?;
            if control.recovery != 0
                || control.conflicts(worker_digest)
                || crate::code_enrollment::db::is_reserved(&mut transaction, worker_digest).await?
                || crate::code_enrollment::db::was_static(&mut transaction, worker_digest).await?
            {
                return Ok(WorkerPairingOutcome::Invalid);
            }
            let node = query_worker_connection!(transaction.connection(), |connection| {
                sqlx::query_scalar(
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
                .fetch_optional(connection)
            })
            .map_err(|_| LedgerError::Write)?;
            if let Some(node) = node {
                crate::code_enrollment::db::reserve(&mut transaction, worker_digest, None).await?;
                return Ok(WorkerPairingOutcome::Enrolled(node));
            }

            let reason = query_worker_connection!(transaction.connection(), |connection| {
                sqlx::query_scalar::<_, i32>(
                "SELECT CASE WHEN revoked THEN 1 WHEN pairing_expires_at_ms <= $3 THEN 2 ELSE 0 END
                 FROM azami_worker_registrations WHERE origin = $1 AND pairing_digest = $2",
            )
            .bind(origin)
            .bind(pairing_digest.as_slice())
            .bind(now_ms)
            .fetch_optional(connection)
            })
            .map_err(|_| LedgerError::Read)?;
            Ok(match reason {
                Some(1) => WorkerPairingOutcome::Revoked,
                Some(2) => WorkerPairingOutcome::Expired,
                _ => WorkerPairingOutcome::Invalid,
            })
        }
        .await;
        transaction
            .finish(result)
            .await
            .map_err(|_| WorkerRegistryError)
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
        query_worker_registry!(self, |pool| sqlx::query_scalar(AUTHENTICATE_WORKER)
            .bind(origin)
            .bind(worker_digest.as_slice())
            .fetch_optional(pool))
    }

    /// Update the label only on the currently authenticated registration.
    ///
    /// # Errors
    /// Returns an error if the registration cannot be updated.
    pub async fn set_worker_display_name(
        &self,
        node_id: &str,
        origin: &str,
        worker_digest: &[u8; 32],
        name: Option<&str>,
    ) -> Result<(), WorkerRegistryError> {
        query_worker_registry!(self, |pool| async {
            sqlx::query(
                "UPDATE azami_worker_registrations SET display_name = $4
             WHERE node_id = $1 AND origin = $2 AND worker_digest = $3 AND NOT revoked
               AND display_name IS DISTINCT FROM $4",
            )
            .bind(node_id)
            .bind(origin)
            .bind(worker_digest.as_slice())
            .bind(name)
            .execute(pool)
            .await
            .map(|_| ())
        })?;
        Ok(())
    }

    /// Read labels for the supplied authorized Nodes, including offline Workers.
    ///
    /// # Errors
    /// Returns an error if the registrations cannot be read.
    pub async fn worker_display_names(
        &self,
        nodes: &[String],
    ) -> Result<std::collections::HashMap<String, String>, WorkerRegistryError> {
        if nodes.is_empty() {
            return Ok(std::collections::HashMap::new());
        }
        let rows: Vec<(String, String)> = query_worker_registry!(self, |pool| async {
            let mut query = sqlx::QueryBuilder::new(
                "SELECT node_id, display_name FROM azami_worker_registrations
                 WHERE NOT revoked AND worker_digest IS NOT NULL AND display_name IS NOT NULL
                   AND node_id IN (",
            );
            let mut ids = query.separated(", ");
            for node in nodes {
                ids.push_bind(node);
            }
            ids.push_unseparated(")");
            query.build_query_as().fetch_all(pool).await
        })?;
        Ok(rows.into_iter().collect())
    }

    /// Revoke an issued credential or an unredeemed pairing link.
    ///
    /// # Errors
    /// Returns an error if the registration cannot be updated.
    pub async fn revoke_worker_registration(
        &self,
        node_id: &str,
    ) -> Result<bool, WorkerRegistryError> {
        self.revoke_worker_registration_with_authority(node_id, None)
            .await
    }

    /// Revoke a Worker under the deployment authority's current registry generation.
    pub async fn revoke_worker_registration_with_authority(
        &self,
        node_id: &str,
        authority: Option<&[u8; 32]>,
    ) -> Result<bool, WorkerRegistryError> {
        self.revoke_worker(node_id, None, authority, None)
            .await
            .map_err(|_| WorkerRegistryError)
    }

    /// Revoke an origin-bound Worker using the exact enrolled Client.
    pub async fn revoke_worker_as_client(
        &self,
        node_id: &str,
        origin: &str,
        credential: &[u8; 32],
    ) -> Result<bool, LedgerError> {
        self.revoke_worker(node_id, Some(origin), None, Some(credential))
            .await
    }

    /// Revoke a Worker at the deployment origin under local bootstrap authority.
    pub async fn revoke_worker_as_bootstrap(
        &self,
        node_id: &str,
        origin: &str,
        authority: &[u8; 32],
    ) -> Result<bool, LedgerError> {
        self.revoke_worker(node_id, Some(origin), Some(authority), None)
            .await
    }

    async fn revoke_worker(
        &self,
        node_id: &str,
        origin: Option<&str>,
        bootstrap: Option<&[u8; 32]>,
        client: Option<&[u8; 32]>,
    ) -> Result<bool, LedgerError> {
        let mut transaction = crate::ledger::ledger_write!(self).await?;
        let result = async {
            if let Some(authority) = bootstrap {
                check_legacy_worker_authority(&mut transaction, authority).await?;
            }
            if let Some(credential) = client {
                let origin = origin.ok_or(LedgerError::RunActorRequired)?;
                use crate::code_enrollment::db;
                if db::control(&mut transaction).await?.recovery != 0
                    || db::active_client_id(&mut transaction, origin, credential).await?.is_none()
                {
                    return Err(LedgerError::RunActorRequired);
                }
            }
            if let Some(origin) = origin {
                let recorded = query_worker_connection!(transaction.connection(), |connection| {
                    sqlx::query_scalar::<_, String>(
                        "SELECT origin FROM azami_worker_registrations WHERE node_id = $1"
                    )
                    .bind(node_id)
                    .fetch_optional(connection)
                })
                .map_err(|_| LedgerError::Write)?;
                if recorded.as_deref().is_some_and(|recorded| recorded != origin) {
                    return Err(LedgerError::RunActorRequired);
                }
            }
            let changed = query_worker_connection!(transaction.connection(), |connection| {
                sqlx::query_scalar::<_, String>(
                    "UPDATE azami_worker_registrations
                     SET revoked = TRUE, worker_digest = NULL
                     WHERE node_id = $1 AND NOT revoked AND (CAST($2 AS TEXT) IS NULL OR origin = $2)
                     RETURNING node_id",
                )
                .bind(node_id)
                .bind(origin)
                .fetch_optional(connection)
            })
            .map(|node| node.is_some())
            .map_err(|_| LedgerError::Write)?;
            if changed {
                crate::code_enrollment::db::cancel_worker_replacements(&mut transaction, node_id)
                    .await?;
            }
            Ok(changed)
        }
        .await;
        transaction.finish(result).await
    }
}

async fn check_legacy_worker_authority(
    tx: &mut LedgerWriteTx,
    authority: &[u8; 32],
) -> Result<(), LedgerError> {
    let control = crate::code_enrollment::db::control(tx).await?;
    if control.recovery != 0 || !control.authorizes(authority) {
        return Err(LedgerError::RunActorRequired);
    }
    Ok(())
}

#[cfg(any(test, feature = "test-fixtures"))]
pub(crate) async fn insert_enrolled_worker(
    transaction: &mut LedgerWriteTx,
    node: &str,
    origin: &str,
    digest: &[u8; 32],
) -> Result<(), LedgerError> {
    query_worker_connection!(transaction.connection(), |connection| async {
        sqlx::query(
            "INSERT INTO azami_worker_registrations
                 (node_id, origin, worker_digest, pairing_expires_at_ms)
             VALUES ($1, $2, $3, 0)",
        )
        .bind(node)
        .bind(origin)
        .bind(digest.as_slice())
        .execute(connection)
        .await
        .map(|_| ())
    })
    .map_err(|_| LedgerError::Write)
}
