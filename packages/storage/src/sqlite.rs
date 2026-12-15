use std::{
    fs,
    io::Read as _,
    path::{Path, PathBuf},
};

use crate::{Backend, ConnectionFailure, MigrationFailure, StorageError, compatibility};
use sqlx::migrate::Migrator;
use sqlx::pool::PoolConnection;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};
use sqlx::{Connection, Sqlite, SqliteConnection, SqlitePool, Transaction};
use tokio::time::Instant;

static MIGRATIONS: Migrator = sqlx::migrate!("./migrations/sqlite");
const APPLICATION_ID: i32 = 0x415A_4D31;
const SET_APPLICATION_ID: &str = "PRAGMA application_id = 0x415A4D31";

struct LedgerFile {
    configured: PathBuf,
    canonical: PathBuf,
    #[cfg(unix)]
    identity: (u64, u64),
}

#[cfg(unix)]
fn file_identity(file: &fs::File) -> Result<(u64, u64), MigrationFailure> {
    use std::os::unix::fs::MetadataExt as _;
    let metadata = file
        .metadata()
        .map_err(|_| MigrationFailure::LedgerTargetChanged)?;
    Ok((metadata.dev(), metadata.ino()))
}

impl LedgerFile {
    fn inspect(configured: PathBuf) -> Result<Self, MigrationFailure> {
        let unknown = MigrationFailure::UnrecognizedLedger;
        let canonical = configured.canonicalize().map_err(|_| unknown)?;
        if !canonical.is_file() {
            return Err(unknown);
        }
        let mut file = fs::File::open(&canonical).map_err(|_| unknown)?;
        let mut header = [0; 72];
        file.read_exact(&mut header).map_err(|_| unknown)?;
        // SQLite stores application_id at offset 68, big-endian. Read it
        // without opening SQLite, which can otherwise recover a hot journal.
        if &header[..16] != b"SQLite format 3\0" || header[68..] != APPLICATION_ID.to_be_bytes() {
            return Err(unknown);
        }
        Ok(Self {
            configured,
            canonical,
            #[cfg(unix)]
            identity: file_identity(&file)?,
        })
    }

    fn verify(&self) -> Result<(), MigrationFailure> {
        let current = Self::inspect(self.configured.clone())
            .map_err(|_| MigrationFailure::LedgerTargetChanged)?;
        #[cfg(unix)]
        if self.identity != current.identity {
            return Err(MigrationFailure::LedgerTargetChanged);
        }
        if self.canonical != current.canonical {
            return Err(MigrationFailure::LedgerTargetChanged);
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
enum Admission<'a> {
    Fresh,
    Existing(&'a LedgerFile),
}

/// Initialize on a private sibling file and publish only the closed database.
async fn initialize_file(
    path: &Path,
    options: &SqliteConnectOptions,
    migrations: &Migrator,
    deadline: Option<Instant>,
) -> Result<(), MigrationFailure> {
    let configured_parent = path.parent().ok_or(MigrationFailure::LedgerTargetChanged)?;
    let parent = configured_parent
        .canonicalize()
        .map_err(|_| MigrationFailure::LedgerTargetChanged)?;
    let name = path
        .file_name()
        .ok_or(MigrationFailure::LedgerTargetChanged)?;
    let target = parent.join(name);
    for suffix in ["-wal", "-journal", "-shm"] {
        let mut sidecar = target.as_os_str().to_owned();
        sidecar.push(suffix);
        if !matches!(fs::symlink_metadata(&sidecar), Err(error) if error.kind() == std::io::ErrorKind::NotFound)
        {
            return Err(MigrationFailure::UnrecognizedLedger);
        }
    }
    let failed = |_| MigrationFailure::Apply;
    let temporary = tempfile::NamedTempFile::new_in(&parent).map_err(failed)?;
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(
            options
                .clone()
                .filename(temporary.path())
                .journal_mode(SqliteJournalMode::Delete),
        )
        .await
        .map_err(|_| MigrationFailure::Apply)?;
    let result = migrate_admitted(&pool, migrations, deadline, Some(Admission::Fresh)).await;
    pool.close().await;
    result?;
    temporary.as_file().sync_all().map_err(failed)?;
    if configured_parent.canonicalize().ok().as_ref() != Some(&parent) {
        return Err(MigrationFailure::LedgerTargetChanged);
    }
    temporary
        .persist_noclobber(target)
        .map_err(|_| MigrationFailure::LedgerTargetChanged)?;
    #[cfg(unix)]
    fs::File::open(parent)
        .and_then(|directory| directory.sync_all())
        .map_err(failed)?;
    Ok(())
}

#[expect(
    clippy::disallowed_methods,
    reason = "The SQLite adapter owns its pool."
)]
pub(super) async fn open_ledger(
    url: &str,
    deadline: Option<Instant>,
) -> Result<SqlitePool, StorageError> {
    let connect_error = |cause| StorageError::Connect(Backend::Sqlite, cause);
    let migration_error = |failure| StorageError::Migrate(Backend::Sqlite, failure);
    let options: SqliteConnectOptions = url
        .parse()
        .map_err(|_| connect_error(ConnectionFailure::InvalidConfiguration))?;
    let location = url
        .trim_start_matches("sqlite://")
        .trim_start_matches("sqlite:");
    let (path, query) = location.split_once('?').unwrap_or((location, ""));
    let has_mode = |wanted| {
        url::form_urlencoded::parse(query.as_bytes())
            .any(|(key, value)| key == "mode" && value == wanted)
    };
    if path == ":memory:" || has_mode("memory") {
        let pool = connect(url).await.map_err(connect_error)?;
        migrate_admitted(&pool, &MIGRATIONS, deadline, Some(Admission::Fresh))
            .await
            .map_err(migration_error)?;
        return Ok(pool);
    }
    let configured = std::path::absolute(options.get_filename())
        .map_err(|_| connect_error(ConnectionFailure::FileInaccessible))?;
    if matches!(fs::symlink_metadata(&configured), Err(error) if error.kind() == std::io::ErrorKind::NotFound)
    {
        if !has_mode("rwc") || !configured.parent().is_some_and(Path::is_dir) {
            return Err(connect_error(ConnectionFailure::FileInaccessible));
        }
        compatibility::within_startup(
            deadline,
            initialize_file(&configured, &options, &MIGRATIONS, deadline),
        )
        .await
        .map_err(migration_error)?;
    }
    let file = std::sync::Arc::new(LedgerFile::inspect(configured).map_err(migration_error)?);
    let pinned = file.clone();
    let pool = SqlitePoolOptions::new()
        .after_connect(move |_, _| {
            let file = pinned.clone();
            Box::pin(async move { file.verify().map_err(sqlx::Error::protocol) })
        })
        .connect_lazy_with(options.filename(&file.canonical).create_if_missing(false));
    migrate_admitted(
        &pool,
        &MIGRATIONS,
        deadline,
        Some(Admission::Existing(&file)),
    )
    .await
    .map_err(migration_error)?;
    Ok(pool)
}

#[cfg(test)]
mod admission_tests;

#[expect(
    clippy::disallowed_methods,
    reason = "The SQLite adapter owns its pool."
)]
pub(super) async fn connect(url: &str) -> Result<SqlitePool, ConnectionFailure> {
    SqlitePool::connect(url).await.map_err(connection_failure)
}

fn connection_failure(error: sqlx::Error) -> ConnectionFailure {
    use ConnectionFailure as Cause;
    match error {
        sqlx::Error::Configuration(_) => Cause::InvalidConfiguration,
        sqlx::Error::PoolTimedOut => Cause::Timeout,
        sqlx::Error::Database(error) => {
            // Extended SQLite codes retain the primary code in the low byte.
            match error
                .code()
                .and_then(|code| code.parse::<u32>().ok())
                .map(|code| code & 0xff)
            {
                Some(5 | 6) => Cause::Busy,                  // BUSY, LOCKED
                Some(3 | 8 | 23) => Cause::PermissionDenied, // PERM, READONLY, AUTH
                Some(10 | 14) => Cause::FileInaccessible,    // IOERR, CANTOPEN
                _ => Cause::Unknown,
            }
        }
        sqlx::Error::Io(error) => match error.kind() {
            std::io::ErrorKind::PermissionDenied => Cause::PermissionDenied,
            std::io::ErrorKind::NotFound => Cause::FileInaccessible,
            std::io::ErrorKind::TimedOut => Cause::Timeout,
            _ => Cause::Unknown,
        },
        _ => Cause::Unknown,
    }
}

pub(super) async fn migrate(
    pool: &SqlitePool,
    deadline: Option<Instant>,
) -> Result<(), MigrationFailure> {
    migrate_with(pool, &MIGRATIONS, deadline).await
}

async fn migrate_with(
    pool: &SqlitePool,
    migrations: &Migrator,
    deadline: Option<Instant>,
) -> Result<(), MigrationFailure> {
    migrate_admitted(pool, migrations, deadline, None).await
}

async fn migrate_admitted(
    pool: &SqlitePool,
    migrations: &Migrator,
    deadline: Option<Instant>,
    admission: Option<Admission<'_>>,
) -> Result<(), MigrationFailure> {
    let failed = |error| compatibility::database_failure(deadline, &error, MigrationFailure::Apply);
    let connection =
        compatibility::within_startup(deadline, async { pool.acquire().await.map_err(failed) })
            .await?;
    let mut lease = MigrationConnection {
        connection,
        restore_busy_timeout: None,
    };
    let result = lease.migrate(migrations, deadline, admission).await;
    lease.finish(result, deadline).await
}

struct MigrationConnection {
    connection: PoolConnection<Sqlite>,
    restore_busy_timeout: Option<i32>,
}

impl Drop for MigrationConnection {
    fn drop(&mut self) {
        if self.restore_busy_timeout.is_some() {
            // Cancellation or restoration failure must not leave a changed
            // busy handler in the pool.
            self.connection.close_on_drop();
        }
    }
}

impl MigrationConnection {
    async fn finish(
        mut self,
        result: Result<(), MigrationFailure>,
        deadline: Option<Instant>,
    ) -> Result<(), MigrationFailure> {
        if matches!(result, Err(MigrationFailure::StartupTimeout)) {
            // The SQLite worker can still be completing a cancelled request.
            // Leave the modified handler marked so Drop closes the connection
            // instead of waiting on that worker or returning it to the pool.
            return result;
        }
        if let Some(original) = self.restore_busy_timeout {
            set_busy_timeout_ms(&mut self.connection, original)
                .await
                .map_err(|error| {
                    compatibility::database_failure(deadline, &error, MigrationFailure::Apply)
                })?;
            self.restore_busy_timeout = None;
        }
        result
    }

    async fn migrate(
        &mut self,
        migrations: &Migrator,
        deadline: Option<Instant>,
        admission: Option<Admission<'_>>,
    ) -> Result<(), MigrationFailure> {
        let failed =
            |error| compatibility::database_failure(deadline, &error, MigrationFailure::Apply);
        compatibility::within_startup(deadline, async {
            if deadline.is_some() {
                let timeout = sqlx::query_scalar("PRAGMA busy_timeout")
                    .fetch_one(&mut *self.connection)
                    .await
                    .map_err(failed)?;
                self.restore_busy_timeout = Some(timeout);
                set_busy_timeout(&mut self.connection, deadline).await?;
            }
            Ok(())
        })
        .await?;

        // Hold the file's write lock throughout inspection and migration.
        let mut transaction = compatibility::within_startup(deadline, async {
            self.connection
                .begin_with("BEGIN IMMEDIATE")
                .await
                .map_err(failed)
        })
        .await?;
        let result = compatibility::within_startup(deadline, async {
            if let Some(admission) = admission {
                match admission {
                    Admission::Existing(file) => {
                        file.verify()?;
                        let marker: i32 = sqlx::query_scalar("PRAGMA application_id")
                            .fetch_one(&mut *transaction)
                            .await
                            .map_err(failed)?;
                        if marker != APPLICATION_ID {
                            return Err(MigrationFailure::LedgerTargetChanged);
                        }
                    }
                    Admission::Fresh => {
                        let empty: bool = sqlx::query_scalar(
                            "SELECT NOT EXISTS (SELECT 1 FROM main.sqlite_schema)",
                        )
                        .fetch_one(&mut *transaction)
                        .await
                        .map_err(failed)?;
                        if !empty {
                            return Err(MigrationFailure::UnrecognizedLedger);
                        }
                        sqlx::query(SET_APPLICATION_ID)
                            .execute(&mut *transaction)
                            .await
                            .map_err(failed)?;
                    }
                }
            }
            validate_and_apply(&mut transaction, migrations, deadline).await?;
            set_busy_timeout(&mut transaction, deadline).await
        })
        .await;
        match result {
            Ok(()) => transaction.commit().await.map_err(failed),
            Err(failure) => {
                transaction.rollback().await.map_err(failed)?;
                Err(failure)
            }
        }
    }
}

async fn set_busy_timeout(
    connection: &mut SqliteConnection,
    deadline: Option<Instant>,
) -> Result<(), MigrationFailure> {
    if let Some(deadline_at) = deadline {
        let millis = compatibility::remaining_timeout_ms(deadline_at)?;
        set_busy_timeout_ms(connection, millis)
            .await
            .map_err(|error| {
                compatibility::database_failure(deadline, &error, MigrationFailure::Apply)
            })?;
    }
    Ok(())
}

async fn set_busy_timeout_ms(
    connection: &mut SqliteConnection,
    millis: i32,
) -> Result<(), sqlx::Error> {
    // PRAGMA assignment does not accept a bind parameter. The value is an integer.
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "PRAGMA busy_timeout = {millis}"
    )))
    .execute(connection)
    .await?;
    Ok(())
}

async fn validate_and_apply(
    transaction: &mut Transaction<'_, Sqlite>,
    migrations: &Migrator,
    deadline: Option<Instant>,
) -> Result<(), MigrationFailure> {
    let entries: Vec<(String, bool)> = sqlx::query_as(
        "SELECT name, type = 'table' FROM sqlite_schema
         WHERE type IN ('table', 'view') AND name NOT GLOB 'sqlite_*'",
    )
    .fetch_all(&mut **transaction)
    .await
    .map_err(|error| compatibility::database_failure(deadline, &error, MigrationFailure::Apply))?;
    let relations = compatibility::Relations::classify(&entries, migrations);
    if relations.history_exists {
        let malformed: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM _sqlx_migrations
             WHERE typeof(version) != 'integer' OR typeof(checksum) != 'blob'
                OR typeof(success) != 'integer' OR success != 1)",
        )
        .fetch_one(&mut **transaction)
        .await
        .map_err(|error| {
            compatibility::database_failure(deadline, &error, MigrationFailure::InvalidHistory)
        })?;
        if malformed {
            return Err(MigrationFailure::InvalidHistory);
        }
    }
    let metadata = if relations.metadata_exists {
        Some(
            sqlx::query_as(
                "SELECT CASE WHEN typeof(singleton) = 'integer' THEN singleton ELSE 0 END,
                CASE WHEN typeof(minimum_generation) = 'integer' THEN minimum_generation ELSE 0 END
         FROM azami_ledger_compatibility LIMIT 2",
            )
            .fetch_all(&mut **transaction)
            .await
            .map_err(|error| {
                compatibility::database_failure(deadline, &error, MigrationFailure::InvalidMetadata)
            })?,
        )
    } else {
        None
    };

    let plan = compatibility::plan(
        &mut **transaction,
        crate::Backend::Sqlite,
        migrations,
        &relations,
        metadata,
        deadline,
    )
    .await?;
    compatibility::apply::<Sqlite>(transaction, migrations, plan, deadline, move |connection| {
        Box::pin(set_busy_timeout(connection, deadline))
    })
    .await
}

#[cfg(test)]
#[tokio::test]
async fn sqlite_busy_code_preserves_the_lock_cause() {
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("ledger.db");
    let options = sqlx::sqlite::SqliteConnectOptions::new()
        .filename(database)
        .create_if_missing(true)
        .busy_timeout(std::time::Duration::ZERO);
    let mut owner = SqliteConnection::connect_with(&options).await.unwrap();
    let mut contender = SqliteConnection::connect_with(&options).await.unwrap();
    sqlx::query("BEGIN IMMEDIATE")
        .execute(&mut owner)
        .await
        .unwrap();
    let error = sqlx::query("BEGIN IMMEDIATE")
        .execute(&mut contender)
        .await
        .unwrap_err();
    assert_eq!(connection_failure(error), ConnectionFailure::Busy);
}

#[cfg(test)]
#[tokio::test]
async fn verifies_sqlite_ledger_compatibility() {
    let directory = tempfile::Builder::new()
        .prefix("azami-storage-")
        .tempdir()
        .unwrap();
    let database = directory.path().join("azami.sqlite");
    let pool = connect(&format!("sqlite://{}?mode=rwc", database.display()))
        .await
        .unwrap();
    crate::migration_tests::ledger_cases!(&pool, &MIGRATIONS, migrate_with);
}

#[cfg(test)]
#[tokio::test]
async fn sqlite_rejects_applied_migration_without_event_table() {
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("restored.sqlite");
    let pool = connect(&format!("sqlite://{}?mode=rwc", database.display()))
        .await
        .unwrap();
    crate::migration_tests::missing_event_table_cases!(&pool, &MIGRATIONS, migrate_with);
}

#[cfg(test)]
#[tokio::test]
async fn rejects_a_restore_missing_the_applied_ledger_table() {
    use std::future::{Future, poll_fn};
    use std::sync::{Arc, mpsc};
    use std::task::Poll;
    use tokio::sync::Notify;

    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("restored.sqlite");
    #[expect(
        clippy::disallowed_methods,
        reason = "The test needs one connection to control the SQLite rollback hook."
    )]
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect(&format!("sqlite://{}?mode=rwc", database.display()))
        .await
        .unwrap();
    migrate(&pool, None).await.unwrap();
    sqlx::query("DROP TABLE azami_ledger_events")
        .execute(&pool)
        .await
        .unwrap();

    for deadline in [
        Some(Instant::now() + std::time::Duration::from_secs(10)),
        None,
    ] {
        let rollback_entered = Arc::new(Notify::new());
        let (release_rollback, release) = mpsc::channel();
        let mut connection = pool.acquire().await.unwrap();
        connection.lock_handle().await.unwrap().set_rollback_hook({
            let entered = Arc::clone(&rollback_entered);
            move || {
                entered.notify_one();
                let _ = release.recv();
            }
        });
        drop(connection);

        let migration = migrate(&pool, deadline);
        tokio::pin!(migration);
        let early_result = tokio::select! {
            biased;
            result = &mut migration => Some(result),
            () = rollback_entered.notified() => {
                poll_fn(|cx| Poll::Ready(match migration.as_mut().poll(cx) {
                    Poll::Ready(result) => Some(result),
                    Poll::Pending => None,
                })).await
            }
        };
        release_rollback.send(()).unwrap();
        let returned_before_rollback = early_result.is_some();
        let result = match early_result {
            Some(result) => result,
            None => migration.await,
        };
        let failure = result.expect_err("an applied ledger migration must have its table");
        assert_eq!(failure.code(), "ledger_schema_incomplete");
        assert!(
            !returned_before_rollback,
            "the migration returned before SQLite finished its rollback"
        );
    }
    let recorded: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM _sqlx_migrations WHERE version = 2")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(recorded, 1);
}

#[cfg(test)]
#[tokio::test]
async fn sqlite_additive_startup_preserves_the_previous_image() {
    let directory = tempfile::tempdir().unwrap();
    let url = format!(
        "sqlite://{}?mode=rwc",
        directory.path().join("ledger.db").display()
    );
    let pool = connect(&url).await.unwrap();
    crate::migration_tests::additive_startup_cases!(
        &pool,
        &MIGRATIONS,
        migrate_with,
        "BEGIN IMMEDIATE",
        "SELECT 1"
    );
}

#[cfg(test)]
#[tokio::test]
async fn sqlite_startup_timeout_does_not_wait_for_busy_handler_restoration() {
    use std::sync::{Arc, mpsc};
    use std::time::Duration;
    use tokio::sync::Notify;
    use tokio::time::timeout;

    let directory = tempfile::tempdir().unwrap();
    let url = format!(
        "sqlite://{}?mode=rwc",
        directory.path().join("ledger.db").display()
    );
    #[expect(
        clippy::disallowed_methods,
        reason = "The test needs one connection to check whether the old handle returns."
    )]
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect(&url)
        .await
        .unwrap();
    let mut connection = pool.acquire().await.unwrap();
    let original: i32 = sqlx::query_scalar("PRAGMA busy_timeout")
        .fetch_one(&mut *connection)
        .await
        .unwrap();
    set_busy_timeout_ms(&mut connection, 1).await.unwrap();
    sqlx::query("CREATE TEMP TABLE migration_connection_marker (id INT)")
        .execute(&mut *connection)
        .await
        .unwrap();

    let restore_started = Arc::new(Notify::new());
    let (release_worker, release) = mpsc::channel::<()>();
    connection
        .lock_handle()
        .await
        .unwrap()
        .set_progress_handler(1, {
            let restore_started = Arc::clone(&restore_started);
            move || {
                restore_started.notify_one();
                let _ = release.recv();
                true
            }
        });

    let lease = MigrationConnection {
        connection,
        restore_busy_timeout: Some(original),
    };
    let finish = lease.finish(Err(MigrationFailure::StartupTimeout), Some(Instant::now()));
    let outcome = timeout(Duration::from_secs(3), async {
        tokio::select! {
            biased;
            result = finish => Some(result),
            () = restore_started.notified() => None,
        }
    })
    .await;
    drop(release_worker);
    assert_eq!(
        outcome.expect("the test must observe a result or the SQLite worker").expect(
            "an expired startup must return without asking the SQLite worker to restore the busy handler"
        ),
        Err(MigrationFailure::StartupTimeout),
    );

    let mut connection = pool.acquire().await.unwrap();
    let marker_exists: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM sqlite_temp_schema WHERE name = 'migration_connection_marker')",
    )
    .fetch_one(&mut *connection)
    .await
    .unwrap();
    assert!(!marker_exists, "the expired connection must be discarded");
    assert_eq!(
        sqlx::query_scalar::<_, i32>("PRAGMA busy_timeout")
            .fetch_one(&mut *connection)
            .await
            .unwrap(),
        original,
    );
}

#[cfg(test)]
#[tokio::test]
async fn sqlite_startup_keeps_the_connection_and_restores_its_busy_timeout() {
    let pool = connect("sqlite::memory:").await.unwrap();
    let original: i32 = sqlx::query_scalar("PRAGMA busy_timeout")
        .fetch_one(&pool)
        .await
        .unwrap();

    migrate(
        &pool,
        Some(Instant::now() + std::time::Duration::from_secs(10)),
    )
    .await
    .unwrap();

    let mut connection = pool.acquire().await.unwrap();
    let current: i32 = sqlx::query_scalar("PRAGMA busy_timeout")
        .fetch_one(&mut *connection)
        .await
        .unwrap();
    let generation: i64 =
        sqlx::query_scalar("SELECT minimum_generation FROM azami_ledger_compatibility")
            .fetch_one(&mut *connection)
            .await
            .unwrap();
    assert_eq!(generation, 1);
    assert_eq!(current, original);
}

#[cfg(test)]
#[tokio::test]
async fn sqlite_refuses_team_naming_migration_on_an_existing_ledger() {
    let pool = connect("sqlite://:memory:").await.unwrap();
    let previous = Migrator {
        migrations: MIGRATIONS
            .iter()
            .filter(|migration| migration.version < 8)
            .cloned()
            .collect::<Vec<_>>()
            .into(),
        ..Migrator::DEFAULT
    };
    migrate_with(&pool, &previous, None).await.unwrap();
    for mode in [
        Some(Instant::now() + std::time::Duration::from_secs(10)),
        None,
    ] {
        assert_eq!(
            migrate(&pool, mode).await,
            Err(MigrationFailure::FreshLedgerRequired)
        );
    }
    let history: i64 = sqlx::query_scalar("SELECT MAX(version) FROM _sqlx_migrations")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(history, 7);
    let projection_objects: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM sqlite_schema WHERE name LIKE 'azami%team_name%'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(projection_objects, 0);
}
