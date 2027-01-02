//! Storage adapters.
//!
//! Every deployment keeps its state in exactly one database. The server picks
//! the adapter from the database URL. PostgreSQL is the reference backend.
//! Use a direct PostgreSQL connection URL for a Supabase-hosted database.
//! SQLite serves single-machine trials.

pub mod code_enrollment;
mod compatibility;
mod ledger;

#[cfg(test)]
mod migration_tests;
mod postgres;
mod sqlite;
#[cfg(any(test, feature = "test-fixtures"))]
#[doc(hidden)]
pub mod test_fixtures;
mod workers;
pub use workers::{CoordinatorTeam, NodeInventoryEntry, NodeInventoryPage, NodeRevocation};
mod writer_diagnostics;

pub use ledger::ObservedSeat;
pub use ledger::event_registry::{LedgerReaderLease, ReaderRenewalFailure};
pub use ledger::member_entry::{
    MemberEntryAccess, MemberEntryAuthorization, MemberEntryQuery, MemberPlacement,
    MemberReadScope, MemberTaskSelection, MemberWriteAdmission, MemberWriteOutcome,
    RecordedMemberCommand, StatusHistoryTarget, placement_event_id,
};
pub use ledger::rebind::{
    MemberRebind, ObservedRebindSource, ObservedWindowRebind, RebindAuthority, RebindDelivery,
    RebindOutcome, ReboundSeatSupport, ReplacedSeat,
};
pub use ledger::seating::{ObservedSeatingWindow, SeatingAdmission, SeatingCommitCheck};
pub use ledger::team_names::TeamRename;
pub use ledger::write_secrets::contains_ledger_secret;
pub use ledger::writer_history::HistoryEvents;
pub use ledger::{
    ActiveMemberSeat, CancellationOffer, CommittedDeliveryInput, DeliveryInputExpiry,
    DeliveryRecoveryCandidate, DeliveryRecoveryScan, DeliveryReoffer, DeliveryReofferReservation,
    InputExpiryOutcome, LedgerActor, LedgerCommandResult, LedgerError, LedgerEvent,
    MessageNoticeOffer, NewLedgerEvent, SeatingCommand, TaskOfferChecks, seating_entries,
    seating_event_id,
};
pub use ledger::{ClosingNotice, ClosingNoticeDetails, FormationNotice, messages};
pub use ledger::{DeliveryRouteCheck, ObservedCreateSource};
pub use ledger::{continuation, managed_restart, reconnect};
#[doc(hidden)]
pub use postgres::postgres_ledger_selector;
#[cfg(any(test, feature = "test-fixtures"))]
#[doc(hidden)]
pub use postgres::{
    PostgresDatabase, PostgresDatabaseError, PostgresTestTargetError, test_postgres_url,
};
pub use workers::WorkerRegistryError;

use std::time::Duration;
use tokio::time::Instant;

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

#[cfg(any(test, feature = "test-fixtures"))]
type OwnedCommitPause = (
    tokio::sync::oneshot::Sender<()>,
    tokio::sync::oneshot::Receiver<()>,
);

/// An open database for this deployment.
pub struct Storage {
    pool: Pool,
    notice_history: ledger::NoticeHistory,
    writer_histories: ledger::writer_history::WriterHistories,
    writer_diagnostics: writer_diagnostics::WriterDiagnostics,
    postgres_writer_gate: std::sync::Arc<tokio::sync::Mutex<()>>,
    #[cfg(any(test, feature = "test-fixtures"))]
    ledger_reads: std::sync::atomic::AtomicU64,
    #[cfg(any(test, feature = "test-fixtures"))]
    lose_prepared_commit_ack: std::sync::atomic::AtomicBool,
    #[cfg(any(test, feature = "test-fixtures"))]
    fail_next_moved_sender_read: std::sync::atomic::AtomicBool,
    #[cfg(any(test, feature = "test-fixtures"))]
    pause_owned_commit: std::sync::Mutex<Option<OwnedCommitPause>>,
    #[cfg(any(test, feature = "test-fixtures"))]
    pause_owned_before_gate: std::sync::Mutex<Option<OwnedCommitPause>>,
}

enum Pool {
    Postgres(sqlx::PgPool),
    Sqlite(sqlx::SqlitePool),
}

impl Storage {
    /// Check connection settings and read an explicit PostgreSQL CA used for
    /// verification without opening a database.
    ///
    /// # Errors
    /// Returns a redacted error for invalid settings or an unreadable CA.
    pub async fn check_connection_settings(url: &str) -> Result<(), StorageError> {
        let backend = Backend::from_url(url).map_err(|_| StorageError::InvalidUrl)?;
        let url = url.trim();
        match backend {
            Backend::Postgres => postgres::connect_options(url)
                .await
                .map(drop)
                .map_err(|cause| StorageError::Connect(backend, cause)),
            Backend::Sqlite => sqlite::connect_options(url).map(drop),
        }
    }

    /// Connect to the database selected by its URL.
    ///
    /// For a new SQLite file, use a URL such as `sqlite://azami.db?mode=rwc`.
    ///
    /// # Errors
    ///
    /// Returns an error if the URL is unsupported or the connection fails.
    pub async fn connect(url: &str) -> Result<Self, StorageError> {
        Self::connect_with_timeout(url, Duration::from_secs(30)).await
    }

    /// Connect within the caller's remaining startup budget.
    ///
    /// # Errors
    /// Returns a redacted error if the URL, connection, or deadline fails.
    pub async fn connect_with_timeout(url: &str, budget: Duration) -> Result<Self, StorageError> {
        let backend = Backend::from_url(url).map_err(|_| StorageError::InvalidUrl)?;
        let url = url.trim();
        let connect = async {
            match backend {
                Backend::Postgres => postgres::connect(url)
                    .await
                    .map(Pool::Postgres)
                    .map_err(|cause| StorageError::Connect(backend, cause)),
                Backend::Sqlite => sqlite::connect(url).await.map(Pool::Sqlite),
            }
        };
        let pool = tokio::time::timeout(budget, connect)
            .await
            .map_err(|_| StorageError::Connect(backend, ConnectionFailure::Timeout))??;
        Ok(Self::from_pool(pool))
    }

    fn from_pool(pool: Pool) -> Self {
        Self::from_pool_with_writer_diagnostics(
            pool,
            writer_diagnostics::WriterDiagnostics::start(),
        )
    }

    fn from_pool_with_writer_diagnostics(
        pool: Pool,
        writer_diagnostics: writer_diagnostics::WriterDiagnostics,
    ) -> Self {
        Self {
            pool,
            notice_history: ledger::NoticeHistory::default(),
            writer_histories: ledger::writer_history::WriterHistories::default(),
            writer_diagnostics,
            postgres_writer_gate: std::sync::Arc::default(),
            #[cfg(any(test, feature = "test-fixtures"))]
            ledger_reads: std::sync::atomic::AtomicU64::new(0),
            #[cfg(any(test, feature = "test-fixtures"))]
            lose_prepared_commit_ack: std::sync::atomic::AtomicBool::new(false),
            #[cfg(any(test, feature = "test-fixtures"))]
            fail_next_moved_sender_read: std::sync::atomic::AtomicBool::new(false),
            #[cfg(any(test, feature = "test-fixtures"))]
            pause_owned_commit: std::sync::Mutex::default(),
            #[cfg(any(test, feature = "test-fixtures"))]
            pause_owned_before_gate: std::sync::Mutex::default(),
        }
    }

    /// Verify the Server's Ledger history or initialize an empty destination.
    ///
    /// # Errors
    /// Refuses unknown destinations and reports connection or migration failures.
    pub async fn open_ledger(url: &str, mode: MigrationMode) -> Result<Self, StorageError> {
        let backend = Backend::from_url(url).map_err(|_| StorageError::InvalidUrl)?;
        let deadline = mode.deadline(backend)?;
        let _sqlite_startup = match (backend, deadline) {
            (Backend::Sqlite, Some(deadline)) => Some(
                tokio::time::timeout_at(deadline, sqlite::STARTUP.lock())
                    .await
                    .map_err(|_| {
                        StorageError::Migrate(backend, MigrationFailure::StartupTimeout)
                    })?,
            ),
            _ => None,
        };
        let budget = deadline
            .map(|end| end.saturating_duration_since(Instant::now()))
            .unwrap_or(Duration::from_secs(30));
        let storage = Self::connect_with_timeout(url, budget).await?;
        storage.migrate_before(deadline).await?;
        if let (Pool::Sqlite(pool), Some(deadline)) = (&storage.pool, deadline) {
            sqlite::enable_wal(pool, deadline).await?;
        }
        Ok(storage)
    }

    /// Commit the next successful prepared mutation and discard its acknowledgement.
    #[cfg(any(test, feature = "test-fixtures"))]
    #[doc(hidden)]
    pub fn lose_next_prepared_commit_acknowledgement(&self) {
        self.lose_prepared_commit_ack
            .store(true, std::sync::atomic::Ordering::Release);
    }

    #[cfg(any(test, feature = "test-fixtures"))]
    #[doc(hidden)]
    pub fn lose_prepared_commit_ack_for_fixture(&self) -> bool {
        self.lose_prepared_commit_ack
            .load(std::sync::atomic::Ordering::Acquire)
    }

    /// Pause the next owned Result after the database completes its commit.
    #[cfg(any(test, feature = "test-fixtures"))]
    #[doc(hidden)]
    pub fn pause_owned_commit_completion(
        &self,
    ) -> (
        tokio::sync::oneshot::Receiver<()>,
        tokio::sync::oneshot::Sender<()>,
    ) {
        Self::pause_owned_write(&self.pause_owned_commit)
    }

    /// Pause an owned Result with its rows staged, before taking the Node gate.
    #[cfg(any(test, feature = "test-fixtures"))]
    #[doc(hidden)]
    pub fn pause_owned_result_before_gate(
        &self,
    ) -> (
        tokio::sync::oneshot::Receiver<()>,
        tokio::sync::oneshot::Sender<()>,
    ) {
        Self::pause_owned_write(&self.pause_owned_before_gate)
    }

    #[cfg(any(test, feature = "test-fixtures"))]
    fn pause_owned_write(
        slot: &std::sync::Mutex<Option<OwnedCommitPause>>,
    ) -> (
        tokio::sync::oneshot::Receiver<()>,
        tokio::sync::oneshot::Sender<()>,
    ) {
        let (complete, wait_completed) = tokio::sync::oneshot::channel();
        let (resume, wait_resume) = tokio::sync::oneshot::channel();
        *slot.lock().expect("owned commit fixture") = Some((complete, wait_resume));
        (wait_completed, resume)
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
        self.migrate_before(mode.deadline(self.backend())?).await
    }

    fn backend(&self) -> Backend {
        match &self.pool {
            Pool::Postgres(_) => Backend::Postgres,
            Pool::Sqlite(_) => Backend::Sqlite,
        }
    }

    async fn migrate_before(&self, deadline: Option<Instant>) -> Result<(), StorageError> {
        match &self.pool {
            Pool::Postgres(pool) => {
                postgres::migrate_diagnosed(pool, deadline, &self.writer_diagnostics).await
            }
            Pool::Sqlite(pool) => {
                sqlite::migrate_diagnosed(pool, deadline, &self.writer_diagnostics).await
            }
        }
        .map_err(|failure| StorageError::Migrate(self.backend(), failure))
    }
}

/// Startup budget for connecting and applying the shipped fresh Ledger migrations.
pub const MIGRATION_STARTUP_BUDGET: Duration = Duration::from_secs(11);

/// Which migration path authorized the database update.
#[derive(Debug, Clone, Copy)]
pub enum MigrationMode {
    /// Apply only the plan that fits within the time remaining before readiness.
    Startup { budget: Duration },
    /// Initialize a verified pre-contract ledger and apply pending migrations.
    Explicit,
}

impl MigrationMode {
    fn deadline(self, backend: Backend) -> Result<Option<Instant>, StorageError> {
        match self {
            Self::Explicit => Ok(None),
            Self::Startup { budget } => {
                Instant::now()
                    .checked_add(budget)
                    .map(Some)
                    .ok_or(StorageError::Migrate(
                        backend,
                        MigrationFailure::StartupTimeout,
                    ))
            }
        }
    }
}

/// A redacted migration failure with a stable operator-facing code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("{}: {}", self.code(), self.remediation())]
pub enum MigrationFailure {
    UnrecognizedLedger,
    RequiresMigration,
    StartupTimeout,
    StartupBudgetInsufficient,
    IncompatibleGeneration,
    InvalidMetadata,
    InvalidHistory,
    MissingMigrationPolicy,
    IncompleteSchema,
    CommitUnconfirmed,
    Apply,
}

impl MigrationFailure {
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::UnrecognizedLedger => "ledger_unrecognized",
            Self::RequiresMigration => "ledger_migration_required",
            Self::StartupTimeout | Self::StartupBudgetInsufficient => "ledger_migration_timeout",
            Self::IncompatibleGeneration => "ledger_generation_incompatible",
            Self::InvalidMetadata => "ledger_metadata_invalid",
            Self::InvalidHistory => "ledger_history_invalid",
            Self::MissingMigrationPolicy => "ledger_migration_policy_missing",
            Self::IncompleteSchema => "ledger_schema_incomplete",
            Self::CommitUnconfirmed | Self::Apply => "ledger_migration_failed",
        }
    }

    #[must_use]
    pub const fn remediation(self) -> MigrationRemediation {
        match self {
            Self::UnrecognizedLedger => MigrationRemediation::SelectFreshLedger,
            Self::RequiresMigration => MigrationRemediation::RunMigration,
            Self::StartupTimeout | Self::StartupBudgetInsufficient => {
                MigrationRemediation::RetryStartup
            }
            Self::IncompatibleGeneration => MigrationRemediation::UseCompatibleRelease,
            Self::InvalidMetadata | Self::InvalidHistory => MigrationRemediation::RecoverLedger,
            Self::MissingMigrationPolicy => MigrationRemediation::UseReleaseWithMigrationPolicy,
            Self::IncompleteSchema => MigrationRemediation::RestoreCompleteBackup,
            Self::CommitUnconfirmed | Self::Apply => MigrationRemediation::CheckDatabaseAndRecover,
        }
    }
}

/// The recovery action for a migration failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MigrationRemediation {
    SelectFreshLedger,
    RunMigration,
    RetryStartup,
    UseCompatibleRelease,
    RecoverLedger,
    UseReleaseWithMigrationPolicy,
    RestoreCompleteBackup,
    CheckDatabaseAndRecover,
}

impl std::fmt::Display for MigrationRemediation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::SelectFreshLedger => {
                "Verify the configured database. Use a fresh destination for a new Ledger."
            }
            Self::RunMigration => "Run the separate migration command before startup.",
            Self::RetryStartup => "Check database contention before retrying server startup.",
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

/// A storage operation that could not complete. Connection URLs and driver
/// diagnostics are omitted because they may contain credentials.
/// A connection failure whose values are safe to expose in diagnostics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ConnectionFailure {
    #[error("The Ledger connection settings are invalid.")]
    InvalidConfiguration,
    #[error(
        "Select an existing, accessible PostgreSQL Ledger schema explicitly in the connection settings."
    )]
    InvalidSchema,
    #[error("The Ledger network endpoint is unreachable.")]
    NetworkUnreachable,
    #[error("The Ledger host could not be resolved.")]
    NameResolution,
    #[error("The Ledger TLS handshake failed.")]
    TlsFailed,
    #[error("The Ledger rejected authentication.")]
    AuthenticationRejected,
    #[error("The configured PostgreSQL database does not exist.")]
    DatabaseMissing,
    #[error("The Ledger connection timed out.")]
    Timeout,
    #[error("The Ledger is temporarily busy or locked.")]
    Busy,
    #[error("The SQLite Ledger file could not be opened. Check the file path and permissions.")]
    FileInaccessible,
    #[error("The Ledger denied access.")]
    PermissionDenied,
    #[error("The Ledger connection failed for an unknown reason.")]
    Unknown,
}

impl ConnectionFailure {
    /// Stable cause in machine-readable diagnostics.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::InvalidConfiguration => "invalid_configuration",
            Self::InvalidSchema => "invalid_ledger_schema",
            Self::NetworkUnreachable => "network_unreachable",
            Self::NameResolution => "name_resolution",
            Self::TlsFailed => "tls_failed",
            Self::AuthenticationRejected => "authentication_rejected",
            Self::DatabaseMissing => "database_missing",
            Self::Timeout => "timeout",
            Self::Busy => "busy",
            Self::FileInaccessible => "file_inaccessible",
            Self::PermissionDenied => "permission_denied",
            Self::Unknown => "unknown",
        }
    }

    /// Whether this cause permits retrying a connection without correcting input.
    #[must_use]
    pub const fn retry_safe(self) -> bool {
        matches!(self, Self::NetworkUnreachable | Self::Timeout | Self::Busy)
    }
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum StorageError {
    #[error("Use a postgres://, postgresql://, or sqlite:// database URL.")]
    InvalidUrl,
    #[error("Could not connect to the {0:?} Ledger. {1}")]
    Connect(Backend, ConnectionFailure),
    #[error("{1}")]
    Migrate(Backend, MigrationFailure),
}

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
