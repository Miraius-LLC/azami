use std::time::Duration;

use sqlx::migrate::{MigrateError, Migration, Migrator};
use tokio::time::{Instant, timeout_at};

use crate::MigrationFailure;

// Keep PostgreSQL's pre-cutover fresh-plan bound for admission of the baseline.
pub(super) const POSTGRES_BASELINE_BOUND: Duration = Duration::from_millis(7_675);

// Both entries are transactional. The successor drops retired authentication
// columns, so upgrading a Ledger already at the baseline requires an explicit
// migration. An empty destination can initialize both entries at startup.
pub(super) fn migration_plan(
    migrator: &Migrator,
    baseline: i64,
    successor: i64,
) -> Result<[&Migration; 2], MigrationFailure> {
    let mut entries = migrator.iter();
    let plan = [baseline, successor].map(|version| {
        entries.next().filter(|entry| {
            entry.version == version && !entry.migration_type.is_down_migration() && !entry.no_tx
        })
    });
    match (plan, entries.next()) {
        ([Some(baseline), Some(successor)], None) => Ok([baseline, successor]),
        _ => Err(MigrationFailure::MissingMigrationPolicy),
    }
}

/// Return whether a validated history includes the authentication successor.
pub(super) fn validate_history(
    records: &[(i64, Vec<u8>, bool)],
    [baseline, successor]: [&Migration; 2],
) -> Result<bool, MigrationFailure> {
    if records
        .first()
        .is_some_and(|(version, _, _)| *version != baseline.version)
    {
        return Err(MigrationFailure::IncompatibleGeneration);
    }
    let matches = |(version, checksum, successful): &(i64, Vec<u8>, bool),
                   migration: &Migration| {
        *successful
            && *version == migration.version
            && checksum.as_slice() == migration.checksum.as_ref()
    };
    match records {
        [record] if matches(record, baseline) => Ok(false),
        [first, second] if matches(first, baseline) && matches(second, successor) => Ok(true),
        _ => Err(MigrationFailure::InvalidHistory),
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

pub(super) fn migration_error(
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

// A lost COMMIT response leaves the outcome uncertain. Reopen the same
// destination on a fresh connection and repeat locked classification once.
pub(super) async fn reconcile_commit(
    first: Result<(), MigrationFailure>,
    inspect: impl Future<Output = Result<(), MigrationFailure>>,
) -> Result<(), MigrationFailure> {
    if first == Err(MigrationFailure::CommitUnconfirmed) {
        inspect.await
    } else {
        first
    }
}

pub(super) fn commit_failure(deadline: Option<Instant>, error: &sqlx::Error) -> MigrationFailure {
    match error {
        sqlx::Error::Io(_) | sqlx::Error::Protocol(_) | sqlx::Error::WorkerCrashed => {
            MigrationFailure::CommitUnconfirmed
        }
        sqlx::Error::Database(database) if database.code().as_deref() == Some("08007") => {
            MigrationFailure::CommitUnconfirmed
        }
        _ => database_failure(deadline, error, MigrationFailure::Apply),
    }
}
