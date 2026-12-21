use sqlx::migrate::{MigrateError, Migration, Migrator};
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
// Keep PostgreSQL's pre-cutover fresh-plan bound for admission of the baseline.
pub(super) const POSTGRES_BASELINE_BOUND: Duration = Duration::from_millis(7_675);

/// Validate the frozen baseline and its ordered, transactional successors.
pub(super) fn release_plan(
    migrator: &Migrator,
    backend: Backend,
) -> Result<Vec<&Migration>, MigrationFailure> {
    let baseline = release_baseline(backend);
    let plan: Vec<_> = migrator.iter().collect();
    if plan.len() != 7
        || plan.iter().enumerate().any(|(offset, entry)| {
            entry.version != baseline + offset as i64
                || entry.migration_type.is_down_migration()
                || entry.no_tx
        })
    {
        return Err(MigrationFailure::MissingMigrationPolicy);
    }
    Ok(plan)
}

pub(super) fn release_baseline(backend: Backend) -> i64 {
    match backend {
        Backend::Sqlite => 20,
        Backend::Postgres => 16,
    }
}

pub(super) fn release_history(
    records: &[(i64, Vec<u8>, bool)],
    plan: &[&Migration],
) -> Result<usize, MigrationFailure> {
    if records
        .first()
        .is_some_and(|(version, _, _)| *version != plan[0].version)
    {
        return Err(MigrationFailure::IncompatibleGeneration);
    }
    if records.is_empty()
        || records.len() > plan.len()
        || records
            .iter()
            .zip(plan)
            .any(|((version, checksum, successful), migration)| {
                !successful
                    || *version != migration.version
                    || checksum != migration.checksum.as_ref()
            })
    {
        return Err(MigrationFailure::InvalidHistory);
    }
    Ok(records.len())
}

pub(super) fn admit_release_suffix(
    applied: usize,
    pending: &[&Migration],
    deadline: Option<Instant>,
) -> Result<(), MigrationFailure> {
    if let Some(deadline) = deadline {
        // Authentication retirement, the seating backfill, and the Report
        // delivery rewrite require explicit migration on an existing Ledger.
        if (applied..applied + pending.len()).any(|step| matches!(step, 1 | 2 | 5)) {
            return Err(MigrationFailure::RequiresMigration);
        }
        if Duration::from_millis(500) * pending.len() as u32
            > deadline.saturating_duration_since(Instant::now())
        {
            return Err(MigrationFailure::StartupBudgetInsufficient);
        }
    }
    Ok(())
}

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
