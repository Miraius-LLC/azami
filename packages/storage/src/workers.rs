//! Durable Worker registrations.

use crate::{
    Pool, Storage,
    ledger::{LedgerConnection, LedgerError, LedgerWriteTx},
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

pub(super) async fn explicitly_revoked_node(
    connection: LedgerConnection<'_>,
    origin: &str,
    node: &str,
) -> Result<bool, LedgerError> {
    let revoked = query_worker_connection!(connection, |connection| {
        sqlx::query_scalar::<_, String>(
            "SELECT node_id FROM azami_worker_registrations
             WHERE origin = $1 AND node_id = $2 AND revoked AND worker_digest IS NULL",
        )
        .bind(origin)
        .bind(node)
        .fetch_optional(connection)
    })
    .map_err(|_| LedgerError::Read)?;
    Ok(revoked.is_some())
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

pub(crate) async fn insert_enrolled_worker(
    transaction: &mut LedgerWriteTx,
    node: &str,
    origin: &str,
    digest: &[u8; 32],
) -> Result<(), LedgerError> {
    query_worker_connection!(transaction.connection(), |connection| async {
        sqlx::query(
            "INSERT INTO azami_worker_registrations
                 (node_id, origin, worker_digest)
             VALUES ($1, $2, $3)",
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

/// A redacted failure to access durable Worker registrations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkerRegistryError;

#[derive(sqlx::FromRow)]
pub struct WorkerInboxCount {
    pub node_id: String,
    pub placement_event_id: Option<String>,
    pub waiting_messages: i64,
}

/// Public metadata for the protected enrollment inventory.
#[derive(serde::Serialize, serde::Deserialize, sqlx::FromRow)]
pub struct NodeInventoryEntry {
    pub kind: String,
    pub id: String,
    pub state: String,
    pub expires_at_ms: Option<i64>,
    pub display_name: Option<String>,
    #[sqlx(skip)]
    pub coordinator_teams: Vec<CoordinatorTeam>,
}

/// An active Team with a current coordinator seat on a Node.
#[derive(serde::Serialize, serde::Deserialize, sqlx::FromRow)]
pub struct CoordinatorTeam {
    pub team_name: Option<String>,
    pub run_id: String,
    pub member_id: String,
}

#[derive(sqlx::FromRow)]
struct NodeInventoryRow {
    #[sqlx(flatten)]
    entry: NodeInventoryEntry,
    team_name: Option<String>,
    run_id: Option<String>,
    member_id: Option<String>,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct NodeInventoryPage {
    pub entries: Vec<NodeInventoryEntry>,
    pub next: Option<String>,
}

// The seat projection drops closed Teams. A rebind keeps its Role, so
// follow its recorded placement back to the Event that assigned the Role.
// Resolve the coordinator Role once per Team, even when several seats or
// earlier placements refer to the same Team.
macro_rules! coordinator_teams_sql {
    ($prefix:expr, $nodes:literal, $payload:literal, $start:literal, $select:literal) => {
        concat!(
            "WITH RECURSIVE ", $prefix, " placement(node_id, team_id, member_id, event_id) AS (
                    SELECT node_id, team_id, member_id, placement_event_id
                    FROM azami_delivery_seats WHERE node_id IN (", $nodes, ")
                    UNION
                    SELECT p.node_id, p.team_id, p.member_id,
                           ", $payload, " -> 'member_rebound' ->> 'previous_placement'
                    FROM placement p JOIN azami_ledger_events e
                      ON e.run_id = p.team_id AND e.event_id = p.event_id
                    WHERE e.event_type = 'member_rebound'
                ), team_starts AS MATERIALIZED (
                    SELECT started.run_id, COALESCE(
                        ", $start, " -> 'run_started_with_communication' -> 'start',
                        ", $start, " -> 'start'
                    ) -> 'definition' ->> 'coordinator' AS coordinator
                    FROM azami_ledger_events started
                    WHERE started.event_type IN ('run_started', 'run_started_with_communication', 'run_started_with_name')
                      AND started.run_id IN (SELECT team_id FROM placement)
                ), coordinator_teams AS (
                    SELECT p.node_id, names.name AS team_name, p.team_id AS run_id, p.member_id
                    FROM placement p
                    JOIN azami_ledger_events e ON e.run_id = p.team_id AND e.event_id = p.event_id
                    JOIN team_starts started ON started.run_id = p.team_id
                    LEFT JOIN azami_active_team_names names ON names.run_id = p.team_id
                    WHERE CASE e.event_type
                        WHEN 'member_seated_with_actor' THEN ", $payload, " -> 'member_seated_with_actor' ->> 'role'
                        WHEN 'member_reseated' THEN ", $payload, " -> 'member_reseated' ->> 'destination'
                        WHEN 'member_transferred' THEN ", $payload, " -> 'member_transferred' ->> 'role'
                    END = started.coordinator
                ) ", $select
        )
    };
}

macro_rules! inventory_sql {
    ($payload:literal, $start:literal) => {
        coordinator_teams_sql!(
            "inventory_candidates AS (
                SELECT kind, id, state, expires_at_ms, display_name FROM (
                    SELECT 'node' AS kind, node_id AS id,
                           CASE WHEN revoked THEN 'revoked_recovery_pending' ELSE 'active' END AS state,
                           CAST(NULL AS BIGINT) AS expires_at_ms, display_name
                    FROM azami_worker_registrations
                    WHERE origin = $1 AND (
                        (worker_digest IS NOT NULL AND NOT revoked) OR (worker_digest IS NULL AND revoked)
                    )
                    UNION ALL
                    SELECT 'request' AS kind, id,
                           CASE state WHEN 1 THEN 'pending' ELSE 'approved' END,
                           expires_at_ms, CAST(NULL AS TEXT) AS display_name
                    FROM azami_enrollment_attempts
                    WHERE origin = $1 AND state IN (1, 2) AND expires_at_ms > $3
                ) candidates
                WHERE (kind || id) > $2
            ),",
            "SELECT id FROM inventory_candidates WHERE kind = 'node'",
            $payload,
            $start,
            ", inventory AS (
                SELECT * FROM inventory_candidates entry
                WHERE entry.state <> 'revoked_recovery_pending'
                   OR EXISTS (SELECT 1 FROM coordinator_teams teams WHERE teams.node_id = entry.id)
                ORDER BY (kind || id) LIMIT $4
            )
            SELECT inventory.*, teams.team_name, teams.run_id, teams.member_id
             FROM inventory LEFT JOIN coordinator_teams teams
               ON inventory.kind = 'node' AND inventory.id = teams.node_id
             ORDER BY (inventory.kind || inventory.id), teams.team_name, teams.run_id"
        )
    };
}

macro_rules! revoked_node_teams_sql {
    ($payload:literal, $start:literal) => {
        coordinator_teams_sql!(
            "",
            "$1",
            $payload,
            $start,
            "SELECT team_name, run_id, member_id FROM coordinator_teams ORDER BY team_name, run_id"
        )
    };
}

impl std::fmt::Display for WorkerRegistryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Could not access Worker registrations.")
    }
}

impl std::error::Error for WorkerRegistryError {}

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
    /// List active Nodes, revoked Nodes with coordinator seats, and open approvals.
    pub async fn node_inventory(
        &self,
        origin: &str,
        after: &str,
    ) -> Result<NodeInventoryPage, LedgerError> {
        const PAGE_SIZE: usize = 24;
        let mut tx = self.begin_ledger_read().await?;
        let result = async {
            let now = tx.database_time_ms().await?;
            macro_rules! read {
                ($connection:ident, $sql:expr) => {
                    sqlx::query_as::<_, NodeInventoryRow>($sql)
                        .bind(origin)
                        .bind(after)
                        .bind(now)
                        .bind(i64::try_from(PAGE_SIZE + 1).unwrap())
                        .fetch_all($connection)
                        .await
                };
            }
            let rows = match tx.connection() {
                LedgerConnection::Sqlite(connection) => {
                    read!(
                        connection,
                        inventory_sql!("e.transition", "started.transition")
                    )
                }
                LedgerConnection::Postgres(connection) => read!(
                    connection,
                    inventory_sql!(
                        "CAST(e.transition AS jsonb)",
                        "CAST(started.transition AS jsonb)"
                    )
                ),
            }
            .map_err(|_| LedgerError::Read)?;
            let mut entries: Vec<NodeInventoryEntry> = Vec::new();
            for row in rows {
                if entries
                    .last()
                    .is_none_or(|last| last.kind != row.entry.kind || last.id != row.entry.id)
                {
                    entries.push(row.entry);
                }
                if let (Some(run_id), Some(member_id)) = (row.run_id, row.member_id) {
                    entries
                        .last_mut()
                        .expect("current inventory entry")
                        .coordinator_teams
                        .push(CoordinatorTeam {
                            team_name: row.team_name,
                            run_id,
                            member_id,
                        });
                }
            }
            let next = (entries.len() > PAGE_SIZE).then(|| {
                entries.truncate(PAGE_SIZE);
                let last = &entries[PAGE_SIZE - 1];
                format!("{}{}", last.kind, last.id)
            });
            Ok(NodeInventoryPage { entries, next })
        }
        .await;
        tx.finish(result).await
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

    /// Authenticate the Worker and read inbox counts for the claimed window in one query.
    ///
    /// # Errors
    /// Returns an error if the registration or counts cannot be read.
    pub async fn authenticate_worker_with_inbox(
        &self,
        origin: &str,
        digest: &[u8; 32],
        pane: &str,
        session: &str,
    ) -> Result<Vec<WorkerInboxCount>, WorkerRegistryError> {
        let clock = match &self.pool {
            Pool::Sqlite(_) => crate::ledger::SQLITE_DATABASE_TIME,
            Pool::Postgres(_) => crate::ledger::POSTGRES_DATABASE_TIME,
        };
        let sql = format!(
            "WITH worker AS ({AUTHENTICATE_WORKER})
             SELECT worker.node_id, seat.placement_event_id,
                 (SELECT COUNT(*) FROM azami_direct_deliveries d
                  JOIN azami_messages m ON m.sequence = d.message_sequence
                  WHERE d.team_id = seat.team_id AND d.member_id = seat.member_id
                    AND d.kind = 'message' AND d.state = 'waiting' AND d.started_ms IS NULL
                    AND d.offer_route IS DISTINCT FROM 'retired'
                    AND m.body_swept = 0 AND m.expires_ms > ({clock})) AS waiting_messages
             FROM worker LEFT JOIN azami_delivery_seats seat
               ON seat.node_id = worker.node_id AND seat.pane_id = $3 AND seat.session_id = $4"
        );
        query_worker_registry!(self, |pool| sqlx::query_as(sqlx::AssertSqlSafe(
            sql.as_str()
        ))
        .bind(origin)
        .bind(digest.as_slice())
        .bind(pane)
        .bind(session)
        .fetch_all(pool))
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

    /// Revoke a fixture's Worker registration.
    ///
    /// # Errors
    /// Returns an error if the registration cannot be updated.
    #[cfg(any(test, feature = "test-fixtures"))]
    pub async fn revoke_worker_registration(
        &self,
        node_id: &str,
    ) -> Result<bool, WorkerRegistryError> {
        self.revoke_worker(node_id, None, None)
            .await
            .map(|changed| changed.is_some())
            .map_err(|_| WorkerRegistryError)
    }

    /// Revoke a Node and return the Teams whose coordinator seats it held.
    pub async fn revoke_worker_as_bootstrap(
        &self,
        node_id: &str,
        origin: &str,
        authority: &[u8; 32],
    ) -> Result<Option<Vec<CoordinatorTeam>>, LedgerError> {
        self.revoke_worker(node_id, Some(origin), Some(authority))
            .await
    }

    async fn revoke_worker(
        &self,
        node_id: &str,
        origin: Option<&str>,
        bootstrap: Option<&[u8; 32]>,
    ) -> Result<Option<Vec<CoordinatorTeam>>, LedgerError> {
        let mut transaction = crate::ledger::ledger_write!(self).await?;
        let result = async {
            if let Some(authority) = bootstrap {
                require_bootstrap_worker_authority(&mut transaction, authority).await?;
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
            if !changed {
                return Ok(None);
            }
            crate::code_enrollment::db::cancel_worker_replacements(&mut transaction, node_id)
                .await?;
            let teams = if bootstrap.is_some() {
                match transaction.connection() {
                    LedgerConnection::Sqlite(connection) => sqlx::query_as(
                        revoked_node_teams_sql!("e.transition", "started.transition"))
                        .bind(node_id).fetch_all(connection).await,
                    LedgerConnection::Postgres(connection) => sqlx::query_as(
                        revoked_node_teams_sql!("CAST(e.transition AS jsonb)", "CAST(started.transition AS jsonb)"))
                        .bind(node_id).fetch_all(connection).await,
                }
                .map_err(|_| LedgerError::Read)?
            } else {
                Vec::new()
            };
            Ok(Some(teams))
        }
        .await;
        transaction.finish(result).await
    }
}

pub(crate) async fn require_bootstrap_worker_authority(
    tx: &mut LedgerWriteTx,
    authority: &[u8; 32],
) -> Result<(), LedgerError> {
    let control = crate::code_enrollment::db::control(tx).await?;
    if control.recovery != 0 || !control.authorizes(authority) {
        return Err(LedgerError::RunActorRequired);
    }
    Ok(())
}
