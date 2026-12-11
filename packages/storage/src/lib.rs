//! Storage adapters.
//!
//! Every deployment keeps its state in exactly one database. The server picks
//! the adapter from the database URL. PostgreSQL is the reference backend.
//! Use a direct PostgreSQL connection URL for a Supabase-hosted database.
//! SQLite serves single-machine trials.

mod compatibility;
mod ledger;
#[cfg(test)]
mod migration_tests;
mod postgres;
mod sqlite;
mod workers;

pub use ledger::event_registry::LedgerReaderLease;
pub use ledger::{LedgerActor, LedgerCommandResult, LedgerError, LedgerEvent, NewLedgerEvent};
#[doc(hidden)]
pub use postgres::{PostgresTestTargetError, test_postgres_url};
pub use workers::{WorkerPairingOutcome, WorkerRegistryError};

use std::time::Duration;
use tokio::time::{Instant, timeout_at};

/// Supported database backends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    Postgres,
    Sqlite,
}

/// Why a database URL was not accepted.
#[derive(Debug, PartialEq, Eq)]
pub enum UrlError {
    UnknownScheme(String),
    Missing,
}

impl std::fmt::Display for UrlError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownScheme(scheme) => write!(f, "unsupported database scheme: {scheme}"),
            Self::Missing => f.write_str("database URL is empty"),
        }
    }
}

impl std::error::Error for UrlError {}

impl Backend {
    /// Choose the backend from a `postgres://`, `postgresql://`, or `sqlite://` URL.
    pub fn from_url(url: &str) -> Result<Self, UrlError> {
        let url = url.trim();
        if url.is_empty() {
            return Err(UrlError::Missing);
        }
        let scheme = url.split_once("://").map_or(url, |(scheme, _)| scheme);
        match scheme {
            "postgres" | "postgresql" => Ok(Self::Postgres),
            "sqlite" => Ok(Self::Sqlite),
            other => Err(UrlError::UnknownScheme(other.to_owned())),
        }
    }
}

/// An open database for this deployment.
pub struct Storage {
    pool: Pool,
}

enum Pool {
    Postgres(sqlx::PgPool),
    Sqlite(sqlx::SqlitePool),
}

impl Storage {
    /// Connect to the database selected by its URL.
    ///
    /// For a new SQLite file, use a URL such as `sqlite://azami.db?mode=rwc`.
    ///
    /// # Errors
    ///
    /// Returns an error if the URL is unsupported or the connection fails.
    pub async fn connect(url: &str) -> Result<Self, StorageError> {
        let backend = Backend::from_url(url).map_err(|_| StorageError::InvalidUrl)?;
        let url = url.trim();
        let pool = match backend {
            Backend::Postgres => postgres::connect(url).await.map(Pool::Postgres),
            Backend::Sqlite => sqlite::connect(url).await.map(Pool::Sqlite),
        }
        .map_err(|_| StorageError::Connect(backend))?;
        Ok(Self { pool })
    }

    /// Check whether this pool can complete a read-only query.
    pub async fn is_reachable(&self) -> bool {
        match &self.pool {
            Pool::Postgres(pool) => sqlx::query("SELECT 1").execute(pool).await.is_ok(),
            Pool::Sqlite(pool) => sqlx::query("SELECT 1").execute(pool).await.is_ok(),
        }
    }

    /// Verify the ledger and apply migrations under the database migration lock.
    ///
    /// # Errors
    ///
    /// Returns an error if the database cannot apply or validate its migrations.
    pub async fn migrate(&self, mode: MigrationMode) -> Result<(), StorageError> {
        let backend = match &self.pool {
            Pool::Postgres(_) => Backend::Postgres,
            Pool::Sqlite(_) => Backend::Sqlite,
        };
        let map_error = |failure| StorageError::Migrate(backend, failure);
        let deadline = match mode {
            MigrationMode::Explicit => None,
            MigrationMode::Startup { budget } => Some(
                Instant::now()
                    .checked_add(budget)
                    .ok_or_else(|| map_error(MigrationFailure::StartupTimeout))?,
            ),
        };
        let run = async {
            match &self.pool {
                Pool::Postgres(pool) => postgres::migrate(pool, deadline).await,
                Pool::Sqlite(pool) => sqlite::migrate(pool, deadline).await,
            }
        };
        match deadline {
            None => run.await,
            Some(deadline) => timeout_at(deadline, run)
                .await
                .unwrap_or(Err(MigrationFailure::StartupTimeout)),
        }
        .map_err(map_error)
    }
}

/// Which migration path authorized the database update.
#[derive(Debug, Clone, Copy)]
pub enum MigrationMode {
    /// Apply only the plan that fits within the time remaining before readiness.
    Startup { budget: Duration },
    /// Initialize a verified pre-contract ledger and apply pending migrations.
    Explicit,
}

/// A redacted migration failure with a stable operator-facing code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MigrationFailure {
    RequiresMigration,
    StartupTimeout,
    IncompatibleGeneration,
    InvalidMetadata,
    InvalidHistory,
    MissingMigrationPolicy,
    IncompleteSchema,
    Apply,
}

impl MigrationFailure {
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::RequiresMigration => "ledger_migration_required",
            Self::StartupTimeout => "ledger_migration_timeout",
            Self::IncompatibleGeneration => "ledger_generation_incompatible",
            Self::InvalidMetadata => "ledger_metadata_invalid",
            Self::InvalidHistory => "ledger_history_invalid",
            Self::MissingMigrationPolicy => "ledger_migration_policy_missing",
            Self::IncompleteSchema => "ledger_schema_incomplete",
            Self::Apply => "ledger_migration_failed",
        }
    }

    #[must_use]
    pub const fn remediation(self) -> MigrationRemediation {
        match self {
            Self::RequiresMigration | Self::StartupTimeout => MigrationRemediation::RunMigration,
            Self::IncompatibleGeneration => MigrationRemediation::UseCompatibleRelease,
            Self::InvalidMetadata | Self::InvalidHistory => MigrationRemediation::RecoverLedger,
            Self::MissingMigrationPolicy => MigrationRemediation::UseReleaseWithMigrationPolicy,
            Self::IncompleteSchema => MigrationRemediation::RestoreCompleteBackup,
            Self::Apply => MigrationRemediation::CheckDatabaseAndRecover,
        }
    }
}

/// The recovery action for a migration failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MigrationRemediation {
    RunMigration,
    UseCompatibleRelease,
    RecoverLedger,
    UseReleaseWithMigrationPolicy,
    RestoreCompleteBackup,
    CheckDatabaseAndRecover,
}

impl std::fmt::Display for MigrationRemediation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::RunMigration => "Run the separate migration command before startup.",
            Self::UseCompatibleRelease => "Use a server release compatible with this ledger.",
            Self::RecoverLedger => {
                "Follow the recovery instructions for the ledger before restarting."
            }
            Self::UseReleaseWithMigrationPolicy => {
                "Use a release with a compatibility declaration for every migration."
            }
            Self::RestoreCompleteBackup => {
                "Restore a complete ledger backup before retrying startup or migration."
            }
            Self::CheckDatabaseAndRecover => {
                "Check database availability and follow the migration recovery instructions."
            }
        })
    }
}

impl std::fmt::Display for MigrationFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code(), self.remediation())
    }
}

/// A storage operation that could not complete. Connection URLs and driver
/// diagnostics are omitted because they may contain credentials.
#[derive(Debug, PartialEq, Eq)]
pub enum StorageError {
    InvalidUrl,
    Connect(Backend),
    Migrate(Backend, MigrationFailure),
}

impl std::fmt::Display for StorageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidUrl => {
                f.write_str("Use a postgres://, postgresql://, or sqlite:// database URL.")
            }
            Self::Connect(Backend::Postgres) => f.write_str(
                "Could not connect to PostgreSQL. Check the database address and credentials.",
            ),
            Self::Connect(Backend::Sqlite) => f.write_str(
                "Could not open the SQLite database. Check the file path and permissions.",
            ),
            Self::Migrate(_, failure) => failure.fmt(f),
        }
    }
}

impl std::error::Error for StorageError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backend_follows_the_url_scheme() {
        assert_eq!(
            Backend::from_url("postgres://db/azami"),
            Ok(Backend::Postgres)
        );
        assert_eq!(Backend::from_url("sqlite://azami.db"), Ok(Backend::Sqlite));
        assert_eq!(
            Backend::from_url("postgresql://postgres:example@db.project.example:5432/postgres"),
            Ok(Backend::Postgres)
        );
        assert_eq!(
            Backend::from_url("supabase://project"),
            Err(UrlError::UnknownScheme("supabase".into()))
        );
        assert_eq!(
            Backend::from_url("mysql://db"),
            Err(UrlError::UnknownScheme("mysql".into()))
        );
        assert_eq!(Backend::from_url("  "), Err(UrlError::Missing));
    }
}
