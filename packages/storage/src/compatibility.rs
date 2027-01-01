use sqlx::migrate::{MigrateError, Migration, Migrator};
use std::time::Duration;
use tokio::time::{Instant, timeout_at};

use crate::MigrationFailure;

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
// An expired notice uses delivery_input_not_sent v3 with a v1 fallback to
// deadline_expired. Earlier Events retain their meaning.
// Change the generation only when older binaries cannot use the ledger.
// Assignment cancellation extends the versioned Event registry. Reader
// agreement gates the new Event; it requires no database migration.
// Member recovery gates the placement and cross-binding Delivery Events
// independently of schema migrations. Earlier Events retain their meaning.
// Server input settlement adds reader-gated delivery_input_abandoned v2
// without a database migration. v1 remains readable with its original
// Member or Operator attribution. v2 has no human actor and links to
// the admission it settles. Older readers block activation and cannot
// reopen the ledger once v2 is active.
// Socket start observations reuse notice rows and preserve prior handoffs.
// Mixed versions may omit notices. Old Servers do not persist the evidence.
// Downgrading the Server against the same Ledger can discard existing socket-start evidence.
// No schema migration or backfill is required.
// Keep PostgreSQL's pre-cutover fresh-plan bound for admission of the baseline.
pub(super) const POSTGRES_BASELINE_BOUND: Duration = Duration::from_millis(7_675);

pub(super) fn release_baseline(migrator: &Migrator) -> Result<&Migration, MigrationFailure> {
    let mut migrations = migrator.iter();
    let baseline = migrations
        .next()
        .ok_or(MigrationFailure::MissingMigrationPolicy)?;
    if migrations.next().is_some() || baseline.migration_type.is_down_migration() || baseline.no_tx
    {
        return Err(MigrationFailure::MissingMigrationPolicy);
    }
    Ok(baseline)
}

pub(super) fn validate_release_history(
    records: &[(i64, Vec<u8>, bool)],
    baseline: &Migration,
) -> Result<(), MigrationFailure> {
    let [(version, checksum, successful)] = records else {
        return Err(
            if records
                .iter()
                .any(|(version, _, _)| *version != baseline.version)
            {
                MigrationFailure::IncompatibleGeneration
            } else {
                MigrationFailure::InvalidHistory
            },
        );
    };
    if *version != baseline.version {
        return Err(MigrationFailure::IncompatibleGeneration);
    }
    if !successful || checksum != baseline.checksum.as_ref() {
        return Err(MigrationFailure::InvalidHistory);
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
