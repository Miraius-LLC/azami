use sqlx::migrate::{Migrate, MigrateError, Migration, Migrator};
use sqlx::{Database, Encode, Executor, IntoArguments, Type};
use std::pin::Pin;
use std::time::Duration;
use tokio::time::{Instant, timeout_at};

use crate::{Backend, MigrationFailure};

// Stage B adds run_roles_added v1 without a database migration. Reader
// registration may activate it before the first Role write. After activation
// binaries without that codec cannot reopen this ledger.
// Deferred recovery adds reader-gated Event kinds without a schema migration.
// Historical deferrals remain readable; unsupported readers block activation
// and cannot rejoin after activation.
// Cancellation notices add cancellation_notice_registered v1 under the same
// reader gate. cancellation_notice_unsupported v1 adds a separately gated
// reason without extending frozen delivery_deferred v1. Previous generic deferrals
// retain their original meaning; no inference/backfill or table migration occurs.
// Cancel and notice registration activate and commit together.
// Codex thread-store deferrals use delivery_deferred v4 with a v1 fallback.
// Other detailed deferrals use delivery_deferred v3. Until all readers support it,
// writers keep recording the compatible base reason without a schema migration.
// Change the generation only when older binaries cannot use the ledger.
// Assignment cancellation extends the versioned Event registry. Reader
// agreement gates the new Event; it requires no database migration.
// Member recovery gates the placement and cross-binding Delivery Events
// independently of schema migrations. Earlier Events retain their meaning.
const SERVER_GENERATION: i64 = 1;
const BASELINE_GENERATION: i64 = 1;
const BASELINE_VERSION: i64 = 1;
const SQLITE_LEDGER_EVENTS_VERSION: i64 = 2;
const POSTGRES_LEDGER_EVENTS_VERSION: i64 = 3;

const EVENT_TABLE: &str = "azami_ledger_events";

const METADATA_TABLE: &str = "azami_ledger_compatibility";
const CREATE_METADATA: &str = "CREATE TABLE azami_ledger_compatibility (
    singleton BIGINT PRIMARY KEY NOT NULL CHECK (singleton = 1),
    minimum_generation BIGINT NOT NULL CHECK (minimum_generation > 0)
)";
const INSERT_MINIMUM: &str =
    "INSERT INTO azami_ledger_compatibility (singleton, minimum_generation) VALUES (1, $1)";
const UPDATE_MINIMUM: &str =
    "UPDATE azami_ledger_compatibility SET minimum_generation = $1 WHERE singleton = 1";

#[derive(Clone, Copy)]
struct Policy {
    fresh_bound: Duration,
    // Only reviewed additive migrations can run at startup on an existing ledger.
    additive_upgrade_bound: Option<Duration>,
    minimum: i64,
}

fn policy(backend: Backend, version: i64) -> Option<Policy> {
    match (backend, version) {
        // The baseline runs SELECT 1 in both adapters. Allow one second for
        // that round trip and the first migration record on an empty database.
        (_, BASELINE_VERSION) => Some(Policy {
            fresh_bound: Duration::from_secs(1),
            additive_upgrade_bound: Some(Duration::from_secs(1)),
            minimum: BASELINE_GENERATION,
        }),
        // SQLite creates an empty event table and its index without a backfill.
        (Backend::Sqlite, SQLITE_LEDGER_EVENTS_VERSION) => Some(Policy {
            fresh_bound: Duration::from_secs(1),
            additive_upgrade_bound: Some(Duration::from_secs(1)),
            minimum: BASELINE_GENERATION,
        }),
        // Building the command index over existing events can exceed startup time.
        (Backend::Sqlite, 3) => Some(Policy {
            fresh_bound: Duration::from_secs(1),
            additive_upgrade_bound: None,
            minimum: BASELINE_GENERATION,
        }),
        // Nullable columns preserve the existing event envelope and require no backfill.
        (Backend::Sqlite, 4) => Some(Policy {
            fresh_bound: Duration::from_secs(1),
            additive_upgrade_bound: Some(Duration::from_secs(1)),
            minimum: BASELINE_GENERATION,
        }),
        // The Event registry starts empty and leaves historical events untouched.
        (Backend::Sqlite, 5) => Some(Policy {
            fresh_bound: Duration::from_secs(1),
            additive_upgrade_bound: Some(Duration::from_secs(1)),
            minimum: BASELINE_GENERATION,
        }),
        // Worker registrations add an empty table without changing ledger Events.
        (Backend::Sqlite, 6) | (Backend::Postgres, 2) => Some(Policy {
            fresh_bound: Duration::from_secs(1),
            additive_upgrade_bound: Some(Duration::from_secs(1)),
            minimum: BASELINE_GENERATION,
        }),
        // The PostgreSQL ledger starts with empty tables and indexes. The
        // existing Worker registrations and compatibility floor remain valid.
        (Backend::Postgres, POSTGRES_LEDGER_EVENTS_VERSION) => Some(Policy {
            fresh_bound: Duration::from_secs(1),
            additive_upgrade_bound: Some(Duration::from_secs(1)),
            minimum: BASELINE_GENERATION,
        }),
        // A new content table leaves Event history and older codecs intact.
        // Version 2 report writes are activated by the Event registry.
        (Backend::Sqlite, 7) => Some(Policy {
            fresh_bound: Duration::from_secs(1),
            additive_upgrade_bound: Some(Duration::from_secs(1)),
            minimum: BASELINE_GENERATION,
        }),
        // Add empty Message tables and indexes and seed the quota counter.
        // Existing Events are not scanned. MessageRecorded has its own reader gate.
        (Backend::Sqlite, 9) | (Backend::Postgres, 5) => Some(Policy {
            fresh_bound: Duration::from_millis(500),
            additive_upgrade_bound: Some(Duration::from_millis(500)),
            minimum: BASELINE_GENERATION,
        }),
        // Add an empty notice table and its index without scanning existing Events.
        (Backend::Sqlite, 10) | (Backend::Postgres, 6) => Some(Policy {
            fresh_bound: Duration::from_millis(500),
            additive_upgrade_bound: Some(Duration::from_millis(500)),
            minimum: BASELINE_GENERATION,
        }),
        // Announcement metadata is additive and existing Messages remain direct.
        (Backend::Sqlite, 11) | (Backend::Postgres, 7) => Some(Policy {
            fresh_bound: Duration::from_millis(500),
            additive_upgrade_bound: Some(Duration::from_millis(500)),
            minimum: BASELINE_GENERATION,
        }),
        // The empty reservation table has no historical backfill. Its writer
        // is enabled only after every live reader supports restart holds.
        (Backend::Sqlite, 12) | (Backend::Postgres, 8) => Some(Policy {
            fresh_bound: Duration::from_millis(250),
            additive_upgrade_bound: Some(Duration::from_millis(250)),
            minimum: BASELINE_GENERATION,
        }),
        // The Task index is built over an empty Event table on fresh startup.
        // Indexing existing Events still requires an explicit migration.
        (Backend::Sqlite, 13) => Some(Policy {
            fresh_bound: Duration::from_millis(50),
            additive_upgrade_bound: None,
            minimum: BASELINE_GENERATION,
        }),
        (Backend::Postgres, 9) => Some(Policy {
            fresh_bound: Duration::from_millis(500),
            additive_upgrade_bound: None,
            minimum: BASELINE_GENERATION,
        }),
        // Delivery reference registration starts empty and does not rewrite Events.
        (Backend::Sqlite, 14) => Some(Policy {
            fresh_bound: Duration::from_millis(25),
            additive_upgrade_bound: Some(Duration::from_millis(100)),
            minimum: BASELINE_GENERATION,
        }),
        (Backend::Postgres, 10) => Some(Policy {
            fresh_bound: Duration::from_millis(100),
            additive_upgrade_bound: Some(Duration::from_millis(100)),
            minimum: BASELINE_GENERATION,
        }),
        // Validate (PostgreSQL) or rebuild (SQLite) the notice foreign key
        // without rewriting Events. Require an explicit migration.
        (Backend::Sqlite, 16) | (Backend::Postgres, 12) => Some(Policy {
            fresh_bound: Duration::from_millis(50),
            additive_upgrade_bound: None,
            minimum: BASELINE_GENERATION,
        }),
        // Continuation ordering, scope and results start in empty tables.
        // The Worker-attributed rebind envelope has its own reader gate.
        (Backend::Sqlite, 17) | (Backend::Postgres, 13) => Some(Policy {
            fresh_bound: Duration::from_millis(250),
            additive_upgrade_bound: Some(Duration::from_millis(250)),
            minimum: BASELINE_GENERATION,
        }),
        // Code enrollment reserves the existing Worker digests in a new registry.
        // Require an explicit upgrade for the backfill. Event codecs are unchanged.
        (Backend::Sqlite, 18) | (Backend::Postgres, 14) => Some(Policy {
            fresh_bound: Duration::from_millis(500),
            additive_upgrade_bound: None,
            minimum: BASELINE_GENERATION,
        }),
        // Worker display names add one nullable column without a historical backfill.
        (Backend::Sqlite, 19) | (Backend::Postgres, 15) => Some(Policy {
            fresh_bound: Duration::from_millis(500),
            additive_upgrade_bound: Some(Duration::from_millis(500)),
            minimum: BASELINE_GENERATION,
        }),
        // Populate the current delivery seats without modifying the Event history.
        // Backfill on an existing Ledger requires an explicit migration.
        (Backend::Sqlite, 20) | (Backend::Postgres, 16) => Some(Policy {
            fresh_bound: Duration::from_millis(500),
            additive_upgrade_bound: None,
            minimum: BASELINE_GENERATION,
        }),
        // A window identity is established from live observations after migration.
        (Backend::Sqlite, 21) | (Backend::Postgres, 17) => Some(Policy {
            fresh_bound: Duration::from_millis(500),
            additive_upgrade_bound: Some(Duration::from_millis(500)),
            minimum: BASELINE_GENERATION,
        }),
        // Record the route chosen at offer time and index direct hook evidence.
        (Backend::Sqlite, 22) | (Backend::Postgres, 18) => Some(Policy {
            fresh_bound: Duration::from_millis(500),
            additive_upgrade_bound: Some(Duration::from_millis(500)),
            minimum: BASELINE_GENERATION,
        }),
        // This explicit upgrade retains existing delivery evidence. SQLite
        // copies its delivery table; PostgreSQL retains the old rows in place.
        (Backend::Sqlite, 23) | (Backend::Postgres, 19) => Some(Policy {
            fresh_bound: Duration::from_millis(500),
            additive_upgrade_bound: None,
            minimum: BASELINE_GENERATION,
        }),
        // Team names add an empty projection and triggers on a fresh ledger.
        (Backend::Sqlite, 8) | (Backend::Postgres, 4) => Some(Policy {
            fresh_bound: Duration::from_millis(match backend {
                Backend::Sqlite => 750,
                Backend::Postgres => 1000,
            }),
            additive_upgrade_bound: Some(Duration::from_secs(1)),
            minimum: BASELINE_GENERATION,
        }),
        #[cfg(test)]
        // Synthetic upgrade shared by the rollback and old-image tests.
        (_, 997) => Some(Policy {
            fresh_bound: Duration::from_secs(1),
            additive_upgrade_bound: Some(Duration::from_secs(1)),
            minimum: BASELINE_GENERATION,
        }),
        #[cfg(test)]
        (_, 999) => Some(Policy {
            fresh_bound: Duration::from_secs(1),
            additive_upgrade_bound: None,
            minimum: BASELINE_GENERATION,
        }),
        #[cfg(test)]
        (_, 1000) => Some(Policy {
            fresh_bound: Duration::from_secs(1),
            additive_upgrade_bound: None,
            minimum: BASELINE_GENERATION + 1,
        }),
        // Preview storage starts empty and leaves Events untouched. On a fresh
        // ledger its two DDL statements follow the empty Delivery reference table.
        (Backend::Sqlite, 15) | (Backend::Postgres, 11) => Some(Policy {
            fresh_bound: Duration::from_millis(25),
            additive_upgrade_bound: Some(Duration::from_millis(500)),
            minimum: BASELINE_GENERATION,
        }),
        _ => None,
    }
}

pub(super) struct Relations {
    pub metadata_exists: bool,
    pub history_exists: bool,
    occupied: bool,
    event_table_exists: bool,
}

impl Relations {
    pub(super) fn classify(entries: &[(String, bool)], migrations: &Migrator) -> Self {
        let mut relations = Self {
            metadata_exists: false,
            history_exists: false,
            occupied: false,
            event_table_exists: false,
        };
        for (name, is_table) in entries {
            if name == METADATA_TABLE {
                relations.metadata_exists = true;
            } else if name == migrations.table_name.as_ref() {
                relations.history_exists = true;
            } else {
                relations.occupied = true;
                if name == EVENT_TABLE && *is_table {
                    relations.event_table_exists = true;
                }
            }
        }
        relations
    }

    pub(super) fn unreadable_history(&self) -> MigrationFailure {
        if self.metadata_exists || self.event_table_exists {
            MigrationFailure::InvalidHistory
        } else {
            MigrationFailure::UnrecognizedLedger
        }
    }
}

// The same absolute deadline constrains pool acquisition, backend locks, and
// schema work. Keep rollback outside the deadline so it can finish first.
pub(super) async fn within_startup<T>(
    deadline: Option<Instant>,
    work: impl Future<Output = Result<T, MigrationFailure>>,
) -> Result<T, MigrationFailure> {
    match deadline {
        Some(deadline) => timeout_at(deadline, work)
            .await
            .unwrap_or(Err(MigrationFailure::StartupTimeout)),
        None => work.await,
    }
}

pub(super) fn remaining_timeout_ms(deadline: Instant) -> Result<i32, MigrationFailure> {
    let remaining = deadline
        .checked_duration_since(Instant::now())
        .filter(|remaining| !remaining.is_zero())
        .ok_or(MigrationFailure::StartupTimeout)?;
    // A zero timeout disables the backend limit. Round up sub-millisecond
    // budgets and let the async deadline enforce the actual boundary.
    let millis = remaining.as_nanos().div_ceil(1_000_000);
    Ok(i32::try_from(millis).unwrap_or(i32::MAX))
}

pub(super) fn database_failure(
    deadline: Option<Instant>,
    error: &sqlx::Error,
    fallback: MigrationFailure,
) -> MigrationFailure {
    let Some(database) = error.as_database_error().filter(|_| deadline.is_some()) else {
        return fallback;
    };
    let timed_out =
        if let Some(postgres) = database.try_downcast_ref::<sqlx::postgres::PgDatabaseError>() {
            matches!(postgres.code(), "55P03" | "57014")
        } else if let Some(sqlite) = database.try_downcast_ref::<sqlx::sqlite::SqliteError>() {
            // SQLite extended codes keep BUSY or LOCKED in the low byte.
            sqlx::error::DatabaseError::code(sqlite)
                .and_then(|code| code.parse::<u32>().ok())
                .is_some_and(|code| matches!(code & 0xff, 5 | 6))
        } else {
            false
        };
    if timed_out {
        MigrationFailure::StartupTimeout
    } else {
        fallback
    }
}

fn migration_error(
    deadline: Option<Instant>,
    error: MigrateError,
    fallback: MigrationFailure,
) -> MigrationFailure {
    match error {
        MigrateError::Execute(error) | MigrateError::ExecuteMigration(error, _) => {
            database_failure(deadline, &error, fallback)
        }
        _ => fallback,
    }
}

enum MetadataWrite {
    Initialize(i64),
    RaiseMinimum(i64),
}

pub(super) struct Plan<'a> {
    metadata_write: Option<MetadataWrite>,
    pending: Vec<&'a Migration>,
}

pub(super) async fn plan<'a>(
    connection: &mut impl Migrate,
    backend: Backend,
    migrations: &'a Migrator,
    relations: &Relations,
    // None denotes no metadata relation; Some requires exactly one valid row.
    metadata: Option<Vec<(i64, i64)>>,
    deadline: Option<Instant>,
) -> Result<Plan<'a>, MigrationFailure> {
    use MigrationFailure::{IncompatibleGeneration, InvalidHistory, InvalidMetadata};

    let fresh = !relations.history_exists && !relations.metadata_exists && !relations.occupied;
    if !fresh && !relations.history_exists {
        return Err(relations.unreadable_history());
    }
    let minimum = match metadata.as_deref() {
        None => None,
        Some([(1, generation)]) if *generation > 0 => Some(*generation),
        Some(_) => return Err(InvalidMetadata),
    };
    if minimum.is_some_and(|generation| generation > SERVER_GENERATION) {
        return Err(IncompatibleGeneration);
    }

    let known = migrations
        .iter()
        .filter(|migration| !migration.migration_type.is_down_migration())
        .map(|migration| {
            policy(backend, migration.version)
                .map(|rule| (migration, rule))
                .ok_or(MigrationFailure::MissingMigrationPolicy)
        })
        .collect::<Result<Vec<_>, _>>()?;
    let applied = if relations.history_exists {
        connection
            .list_applied_migrations(&migrations.table_name)
            .await
            .map_err(|error| migration_error(deadline, error, relations.unreadable_history()))?
    } else {
        Vec::new()
    };

    // Applied migrations must form an exact prefix of this build's history.
    if relations.history_exists && applied.is_empty() {
        return Err(relations.unreadable_history());
    }
    for (index, (entry, (expected, _))) in applied.iter().zip(&known).enumerate() {
        if entry.version != expected.version || entry.checksum != expected.checksum {
            return Err(if index == 0 {
                relations.unreadable_history()
            } else {
                InvalidHistory
            });
        }
    }
    if applied.len() > known.len() {
        return Err(IncompatibleGeneration);
    }
    let event_table_version = match backend {
        Backend::Sqlite => SQLITE_LEDGER_EVENTS_VERSION,
        Backend::Postgres => POSTGRES_LEDGER_EVENTS_VERSION,
    };
    if !relations.event_table_exists
        && applied
            .iter()
            .any(|entry| entry.version == event_table_version)
    {
        return Err(MigrationFailure::IncompleteSchema);
    }
    let initialize = if fresh {
        Some(SERVER_GENERATION)
    } else if minimum.is_none() {
        if !matches!(applied.as_slice(), [entry] if entry.version == BASELINE_VERSION) {
            return Err(InvalidHistory);
        }
        if deadline.is_some() {
            return Err(MigrationFailure::RequiresMigration);
        }
        Some(BASELINE_GENERATION)
    } else {
        None
    };

    let pending: Vec<_> = known.into_iter().skip(applied.len()).collect();
    let previous_minimum = minimum.or(initialize).expect("validated minimum");
    let mut next_minimum = previous_minimum;
    let mut bound = Duration::ZERO;
    for (migration, rule) in &pending {
        // These adapters keep the compatibility record, schema, and history
        // transactional. A non-transactional migration needs its own design.
        if migration.no_tx {
            return Err(MigrationFailure::Apply);
        }
        next_minimum = next_minimum.max(rule.minimum);
        if deadline.is_some() {
            let limit = if fresh {
                Some(rule.fresh_bound)
            } else if rule.minimum <= previous_minimum {
                rule.additive_upgrade_bound
            } else {
                None
            };
            bound = bound.saturating_add(limit.ok_or(MigrationFailure::RequiresMigration)?);
        }
    }
    // The SQLite adapter classifies the destination inside BEGIN IMMEDIATE.
    // Empty SQLite initialization uses the remaining deadline directly.
    if let Some(deadline) = deadline
        && (backend != Backend::Sqlite || !fresh)
        && !pending.is_empty()
        && bound > deadline.saturating_duration_since(Instant::now())
    {
        return Err(MigrationFailure::StartupBudgetInsufficient);
    }

    let metadata_write = if initialize.is_some() {
        Some(MetadataWrite::Initialize(next_minimum))
    } else if next_minimum > previous_minimum {
        Some(MetadataWrite::RaiseMinimum(next_minimum))
    } else {
        None
    };
    Ok(Plan {
        metadata_write,
        pending: pending
            .into_iter()
            .map(|(migration, _)| migration)
            .collect(),
    })
}

type TimeoutUpdate<'connection> =
    Pin<Box<dyn Future<Output = Result<(), MigrationFailure>> + Send + 'connection>>;

pub(super) async fn apply<DB: Database>(
    connection: &mut DB::Connection,
    migrations: &Migrator,
    plan: Plan<'_>,
    deadline: Option<Instant>,
    mut refresh_timeouts: impl for<'connection> FnMut(
        &'connection mut DB::Connection,
    ) -> TimeoutUpdate<'connection>,
) -> Result<(), MigrationFailure>
where
    DB::Connection: Migrate,
    for<'c> &'c mut DB::Connection: Executor<'c, Database = DB>,
    DB::Arguments: IntoArguments<DB>,
    i64: for<'q> Encode<'q, DB> + Type<DB>,
{
    if let Some(write) = plan.metadata_write {
        let (statement, minimum) = match write {
            MetadataWrite::Initialize(minimum) => {
                refresh_timeouts(connection).await?;
                sqlx::query(CREATE_METADATA)
                    .execute(&mut *connection)
                    .await
                    .map_err(|error| database_failure(deadline, &error, MigrationFailure::Apply))?;
                (INSERT_MINIMUM, minimum)
            }
            MetadataWrite::RaiseMinimum(minimum) => (UPDATE_MINIMUM, minimum),
        };
        refresh_timeouts(connection).await?;
        sqlx::query(statement)
            .bind(minimum)
            .execute(&mut *connection)
            .await
            .map_err(|error| database_failure(deadline, &error, MigrationFailure::Apply))?;
    }

    if !plan.pending.is_empty() {
        refresh_timeouts(connection).await?;
        connection
            .ensure_migrations_table(&migrations.table_name)
            .await
            .map_err(|error| migration_error(deadline, error, MigrationFailure::Apply))?;
    }
    for migration in plan.pending {
        // Each step gets only the remaining budget, including on the server
        // after cancellation of the client request.
        refresh_timeouts(connection).await?;
        connection
            .apply(&migrations.table_name, migration)
            .await
            .map_err(|error| migration_error(deadline, error, MigrationFailure::Apply))?;
    }
    Ok(())
}
