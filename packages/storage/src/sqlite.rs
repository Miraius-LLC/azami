use crate::writer_diagnostics::{WriterDiagnostics, writer_entry};
use crate::{Backend, ConnectionFailure, MigrationFailure, StorageError, compatibility};
use sqlx::migrate::{Migrate, Migrator};
use sqlx::pool::PoolConnection;
use sqlx::sqlite::SqliteConnectOptions;
use sqlx::{Connection, Sqlite, SqliteConnection, SqlitePool, Transaction};
use tokio::time::Instant;

pub(crate) static MIGRATIONS: Migrator = sqlx::migrate!("./migrations/sqlite");

#[cfg(test)]
mod admission_tests;

#[cfg(test)]
tokio::task_local! {
    static EXPIRE_BEFORE_SCHEMA_WRITE: bool;
}

pub(super) fn connect_options(url: &str) -> Result<SqliteConnectOptions, StorageError> {
    let mut options: SqliteConnectOptions = url
        .parse()
        .map_err(|error| StorageError::Connect(Backend::Sqlite, connection_failure(error)))?;
    let location = url
        .trim_start_matches("sqlite://")
        .trim_start_matches("sqlite:");
    let (database, query) = location.split_once('?').unwrap_or((location, ""));
    let memory = database == ":memory:"
        || url::form_urlencoded::parse(query.as_bytes())
            .any(|(key, value)| key == "mode" && value == "memory");
    if !memory {
        options = options.shared_cache(false);
    }
    Ok(options)
}

#[expect(
    clippy::disallowed_methods,
    reason = "The SQLite adapter owns its pool."
)]
pub(super) async fn connect(url: &str) -> Result<SqlitePool, StorageError> {
    let options = connect_options(url)?;
    SqlitePool::connect_with(options).await.map_err(|error| {
        if not_a_database(&error) {
            StorageError::Migrate(Backend::Sqlite, MigrationFailure::UnrecognizedLedger)
        } else {
            StorageError::Connect(Backend::Sqlite, connection_failure(error))
        }
    })
}

// File-backed deployments serve one Ledger per process. Hold the startup
// gate through the post-admission journal switch, which SQLite cannot
// execute inside the migration transaction.
pub(super) static STARTUP: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

pub(super) async fn enable_wal(pool: &SqlitePool, deadline: Instant) -> Result<(), StorageError> {
    let result = async {
        compatibility::remaining_timeout_ms(deadline)?;
        let mut lease = MigrationConnection::acquire(pool, Some(deadline)).await?;
        let result = compatibility::within_startup(Some(deadline), async {
            lease.cap_busy_timeout(deadline).await?;
            // The async deadline alone cannot stop SQL already queued on the worker.
            compatibility::remaining_timeout_ms(deadline)?;
            let mode: String = sqlx::query_scalar("PRAGMA journal_mode = WAL")
                .fetch_one(&mut *lease.connection)
                .await
                .map_err(|error| {
                    compatibility::database_failure(Some(deadline), &error, MigrationFailure::Apply)
                })?;
            match mode.as_str() {
                "wal" | "memory" => Ok(()),
                _ => Err(MigrationFailure::Apply),
            }
        })
        .await;
        lease.finish(result, Some(deadline)).await
    }
    .await;
    result.map_err(|cause| StorageError::Migrate(Backend::Sqlite, cause))
}

fn not_a_database(error: &sqlx::Error) -> bool {
    error
        .as_database_error()
        .and_then(|error| error.code())
        .and_then(|code| code.parse::<u32>().ok())
        .is_some_and(|code| code & 0xff == 26) // SQLITE_NOTADB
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

pub(super) async fn migrate_diagnosed(
    pool: &SqlitePool,
    deadline: Option<Instant>,
    diagnostics: &WriterDiagnostics,
) -> Result<(), MigrationFailure> {
    let first = migrate_with_diagnostics(pool, &MIGRATIONS, deadline, diagnostics).await;
    compatibility::reconcile_commit(
        first,
        migrate_with_diagnostics(pool, &MIGRATIONS, deadline, diagnostics),
    )
    .await
}

#[cfg(test)]
async fn migrate(pool: &SqlitePool, deadline: Option<Instant>) -> Result<(), MigrationFailure> {
    migrate_diagnosed(pool, deadline, &WriterDiagnostics::default()).await
}

#[cfg(test)]
pub(crate) async fn migrate_with(
    pool: &SqlitePool,
    migrations: &Migrator,
    deadline: Option<Instant>,
) -> Result<(), MigrationFailure> {
    migrate_with_diagnostics(pool, migrations, deadline, &WriterDiagnostics::default()).await
}

async fn migrate_with_diagnostics(
    pool: &SqlitePool,
    migrations: &Migrator,
    deadline: Option<Instant>,
    diagnostics: &WriterDiagnostics,
) -> Result<(), MigrationFailure> {
    let mut lease = MigrationConnection::acquire(pool, deadline).await?;
    let result = lease.migrate(migrations, deadline, diagnostics).await;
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
    async fn acquire(
        pool: &SqlitePool,
        deadline: Option<Instant>,
    ) -> Result<Self, MigrationFailure> {
        let connection = compatibility::within_startup(deadline, async {
            pool.acquire().await.map_err(|error| {
                compatibility::database_failure(deadline, &error, MigrationFailure::Apply)
            })
        })
        .await?;
        Ok(Self {
            connection,
            restore_busy_timeout: None,
        })
    }

    async fn cap_busy_timeout(&mut self, deadline: Instant) -> Result<(), MigrationFailure> {
        let timeout = sqlx::query_scalar("PRAGMA busy_timeout")
            .fetch_one(&mut *self.connection)
            .await
            .map_err(|error| {
                compatibility::database_failure(Some(deadline), &error, MigrationFailure::Apply)
            })?;
        self.restore_busy_timeout = Some(timeout);
        set_busy_timeout(&mut self.connection, Some(deadline)).await
    }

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
        diagnostics: &WriterDiagnostics,
    ) -> Result<(), MigrationFailure> {
        let failed = |error| {
            if not_a_database(&error) {
                MigrationFailure::UnrecognizedLedger
            } else {
                compatibility::database_failure(deadline, &error, MigrationFailure::Apply)
            }
        };
        compatibility::within_startup(deadline, async {
            if let Some(deadline) = deadline {
                self.cap_busy_timeout(deadline).await?;
            }
            Ok(())
        })
        .await?;

        // Hold the file's write lock throughout inspection and migration.
        let (mut transaction, writer) = compatibility::within_startup(deadline, async {
            diagnostics
                .acquire(
                    writer_entry!(),
                    self.connection.begin_with("BEGIN IMMEDIATE"),
                )
                .await
                .map_err(failed)
        })
        .await?;
        let result = compatibility::within_startup(deadline, async {
            #[cfg(test)]
            if EXPIRE_BEFORE_SCHEMA_WRITE.try_with(|expire| *expire) == Ok(true) {
                // Let the startup deadline expire with the transaction open.
                std::future::pending::<()>().await;
            }
            validate_and_apply(&mut transaction, migrations, deadline).await?;
            set_busy_timeout(&mut transaction, deadline).await
        })
        .await;
        let result = result.and_then(|()| {
            if deadline.is_some_and(|deadline| deadline <= Instant::now()) {
                return Err(MigrationFailure::StartupTimeout);
            }
            Ok(())
        });
        // Finish commit or rollback once started so its outcome is known.
        match result {
            Ok(()) => writer
                .complete(true, transaction.commit())
                .await
                .map_err(|error| compatibility::commit_failure(deadline, &error)),
            Err(failure) => {
                writer
                    .complete(false, transaction.rollback())
                    .await
                    .map_err(failed)?;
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

pub(crate) const MIGRATION_HISTORY_QUERY: &str =
    "SELECT version, checksum, success = 1 AND typeof(success) = 'integer'
         FROM main._sqlx_migrations ORDER BY version";

const BASELINE_SCHEMA: &str = include_str!("sqlite_baseline_catalog.txt");

async fn validate_and_apply(
    transaction: &mut Transaction<'_, Sqlite>,
    migrations: &Migrator,
    deadline: Option<Instant>,
) -> Result<(), MigrationFailure> {
    let baseline = compatibility::release_baseline(migrations)?;
    let fail = |failure| {
        move |error: sqlx::Error| compatibility::database_failure(deadline, &error, failure)
    };
    let objects: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT type, name, sql FROM main.sqlite_schema
         WHERE name NOT GLOB 'sqlite_*' AND sql IS NOT NULL ORDER BY type, name",
    )
    .fetch_all(&mut **transaction)
    .await
    .map_err(fail(MigrationFailure::Apply))?;

    if objects.is_empty() {
        set_busy_timeout(transaction, deadline).await?;
        transaction
            .ensure_migrations_table(&migrations.table_name)
            .await
            .map_err(|error| {
                compatibility::migration_error(deadline, error, MigrationFailure::Apply)
            })?;
        set_busy_timeout(transaction, deadline).await?;
        transaction
            .apply(&migrations.table_name, baseline)
            .await
            .map_err(|error| {
                compatibility::migration_error(deadline, error, MigrationFailure::Apply)
            })?;
        return Ok(());
    }
    if !objects
        .iter()
        .any(|(kind, name, _)| kind == "table" && name == "_sqlx_migrations")
    {
        return Err(MigrationFailure::UnrecognizedLedger);
    }
    let records = sqlx::query_as(MIGRATION_HISTORY_QUERY)
        .fetch_all(&mut **transaction)
        .await
        .map_err(fail(MigrationFailure::InvalidHistory))?;
    compatibility::validate_release_history(&records, baseline)?;

    let actual: std::collections::HashSet<_> = objects
        .iter()
        .filter(|(_, name, _)| name != "_sqlx_migrations")
        .map(|(kind, name, sql)| {
            format!(
                "{kind}\t{name}\t{}",
                sql.split_whitespace().collect::<Vec<_>>().join(" ")
            )
        })
        .collect();
    if !BASELINE_SCHEMA.lines().all(|entry| actual.contains(entry)) {
        return Err(MigrationFailure::IncompleteSchema);
    }
    let seeds: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM main.azami_enrollment_control WHERE singleton = 1)
         AND EXISTS(SELECT 1 FROM main.azami_message_body_usage WHERE team = '' AND member = '')",
    )
    .fetch_one(&mut **transaction)
    .await
    .map_err(fail(MigrationFailure::IncompleteSchema))?;
    if !seeds {
        return Err(MigrationFailure::IncompleteSchema);
    }
    Ok(())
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
        let rollback_deadline = Instant::now() + std::time::Duration::from_secs(5);
        let early_result = tokio::time::timeout_at(rollback_deadline, async {
            tokio::select! {
                biased;
                result = &mut migration => Some(result),
                () = rollback_entered.notified() => {
                    poll_fn(|cx| Poll::Ready(match migration.as_mut().poll(cx) {
                        Poll::Ready(result) => Some(result),
                        Poll::Pending => None,
                    })).await
                }
            }
        })
        .await
        .expect("timed out waiting for the incomplete-schema rollback hook");
        release_rollback.send(()).unwrap();
        let returned_before_rollback = early_result.is_some();
        let result = match early_result {
            Some(result) => result,
            None => tokio::time::timeout_at(rollback_deadline, migration)
                .await
                .expect("timed out waiting for the incomplete-schema rollback to finish"),
        };
        let failure = result.expect_err("an applied ledger migration must have its table");
        assert_eq!(failure.code(), "ledger_schema_incomplete");
        assert!(
            !returned_before_rollback,
            "the migration returned before SQLite finished its rollback"
        );
    }
    let recorded: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM _sqlx_migrations WHERE version = 1")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(recorded, 1);
}

#[cfg(test)]
#[tokio::test]
async fn fresh_sqlite_expiry_rolls_back_after_the_first_schema_write() {
    use sqlx::SqlSafeStr as _;

    let baseline = compatibility::release_baseline(&MIGRATIONS).unwrap();
    // Keep both metadata notifications in one SQLite statement. The SQLite
    // worker can then reach the second hook even after the async deadline.
    let sql = sqlx::AssertSqlSafe(format!(
        "{}\nCREATE TRIGGER test_repeat_history_write AFTER INSERT ON _sqlx_migrations
         BEGIN UPDATE _sqlx_migrations SET execution_time = 0 WHERE version = NEW.version; END;",
        baseline.sql.as_str(),
    ))
    .into_sql_str();
    let baseline = sqlx::migrate::Migration::new(
        baseline.version,
        baseline.description.clone(),
        baseline.migration_type,
        sql,
        baseline.no_tx,
    );
    let migrations = Migrator {
        migrations: vec![baseline].into(),
        ..Migrator::DEFAULT
    };
    bounded_fresh_sqlite_expiry_rollback(false, &migrations).await;
}

#[cfg(test)]
#[tokio::test]
async fn fresh_sqlite_expiry_rolls_back_before_the_first_schema_write() {
    bounded_fresh_sqlite_expiry_rollback(true, &MIGRATIONS).await;
}

#[cfg(test)]
async fn bounded_fresh_sqlite_expiry_rollback(expire_before_write: bool, migrations: &Migrator) {
    use std::{
        cell::Cell,
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
        time::Duration,
    };

    let deadline = Instant::now() + Duration::from_secs(5);
    let stage = Cell::new("opening SQLite connections");
    let write_pauses = Arc::new(AtomicUsize::new(0));
    let result = tokio::time::timeout_at(
        deadline,
        fresh_sqlite_expiry_rolls_back(
            expire_before_write,
            migrations,
            &stage,
            Arc::clone(&write_pauses),
        ),
    )
    .await;
    assert!(
        result.is_ok(),
        "SQLite rollback fixture timed out while {} (write pauses: {})",
        stage.get(),
        write_pauses.load(Ordering::Relaxed),
    );
}

#[cfg(test)]
async fn fresh_sqlite_expiry_rolls_back(
    expire_before_write: bool,
    migrations: &Migrator,
    stage: &std::cell::Cell<&str>,
    write_pauses: std::sync::Arc<std::sync::atomic::AtomicUsize>,
) {
    use std::{
        future::{Future, poll_fn},
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
            mpsc,
        },
        task::Poll,
        time::Duration,
    };
    use tokio::{sync::Notify, time::sleep_until};

    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("fresh.sqlite");
    #[expect(
        clippy::disallowed_methods,
        reason = "The test must drive the connection with the SQLite hooks."
    )]
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect(&format!("sqlite://{}?mode=rwc", path.display()))
        .await
        .unwrap();
    let mut observer =
        SqliteConnection::connect_with(&sqlx::sqlite::SqliteConnectOptions::new().filename(path))
            .await
            .unwrap();

    let metadata_writes = Arc::new(AtomicUsize::new(0));
    let paused = Arc::new(Notify::new());
    let rolled_back = Arc::new(Notify::new());
    let (release_write, blocked_write) = mpsc::channel();
    let (release_rollback, blocked_rollback) = mpsc::channel();
    stage.set("installing the SQLite hooks");
    let mut connection = pool.acquire().await.unwrap();
    {
        let mut handle = connection.lock_handle().await.unwrap();
        handle.set_update_hook({
            let metadata_writes = Arc::clone(&metadata_writes);
            move |update| {
                // The metadata row can only be written after CREATE TABLE.
                if update.table == "_sqlx_migrations" {
                    metadata_writes.fetch_add(1, Ordering::Relaxed);
                }
            }
        });
        handle.set_progress_handler(1, {
            let paused = Arc::clone(&paused);
            let metadata_writes = Arc::clone(&metadata_writes);
            let mut blocked_write = Some(blocked_write);
            move || {
                // A subsequent metadata update cannot wait for another release.
                if metadata_writes.load(Ordering::Relaxed) != 0
                    && let Some(blocked_write) = blocked_write.take()
                {
                    write_pauses.fetch_add(1, Ordering::Relaxed);
                    paused.notify_one();
                    let _ = blocked_write.recv();
                }
                true
            }
        });
        handle.set_rollback_hook({
            let rolled_back = Arc::clone(&rolled_back);
            move || {
                rolled_back.notify_one();
                let _ = blocked_rollback.recv();
            }
        });
    }
    drop(connection);

    stage.set("waiting for the schema write or rollback hook");
    let deadline = Instant::now() + Duration::from_secs(2);
    let migration = EXPIRE_BEFORE_SCHEMA_WRITE.scope(
        expire_before_write,
        migrate_with(&pool, migrations, Some(deadline)),
    );
    tokio::pin!(migration);
    let wrote_before_rollback = tokio::select! {
        result = &mut migration => panic!("migration returned before rollback: {result:?}"),
        () = paused.notified() => true,
        () = rolled_back.notified() => false,
    };
    if wrote_before_rollback {
        stage.set("waiting for the migration deadline");
        tokio::select! {
            result = &mut migration => panic!("migration returned while the write was paused: {result:?}"),
            () = sleep_until(deadline) => {}
        }
        release_write.send(()).unwrap();
        stage.set("waiting for rollback after releasing the schema write");
        tokio::select! {
            result = &mut migration => panic!("migration returned before rollback: {result:?}"),
            () = rolled_back.notified() => {}
        }
    }
    stage.set("checking the pending rollback");
    let early_result = poll_fn(|cx| Poll::Ready(migration.as_mut().poll(cx))).await;
    release_rollback.send(()).unwrap();
    assert_eq!(
        early_result,
        Poll::Pending,
        "migration returned before SQLite finished rollback"
    );
    assert_eq!(wrote_before_rollback, !expire_before_write);
    stage.set("waiting for migration to report rollback");
    assert_eq!(migration.await, Err(MigrationFailure::StartupTimeout));
    if !expire_before_write {
        assert!(metadata_writes.load(Ordering::Relaxed) >= 2);
    }
    stage.set("checking the rolled-back schema");
    let objects: Vec<String> =
        sqlx::query_scalar("SELECT name FROM sqlite_schema WHERE name NOT GLOB 'sqlite_*'")
            .fetch_all(&mut observer)
            .await
            .unwrap();
    assert!(objects.is_empty(), "{objects:?}");
}

#[cfg(test)]
#[tokio::test]
async fn sqlite_startup_inspects_objects_committed_by_the_previous_writer() {
    use std::time::Duration;

    let directory = tempfile::tempdir().unwrap();
    let pool = connect(&format!(
        "sqlite://{}?mode=rwc",
        directory.path().join("occupied.sqlite").display()
    ))
    .await
    .unwrap();
    let mut writer = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
    sqlx::query("CREATE VIEW other_application AS SELECT 42 AS value")
        .execute(&mut *writer)
        .await
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    let (diagnostics, _records, mut acquiring) = crate::writer_diagnostics::tests::recorder(1);
    let migration = migrate_diagnosed(&pool, Some(deadline), &diagnostics);
    tokio::pin!(migration);
    tokio::select! {
        biased;
        result = &mut migration => panic!("migration completed while the writer held the lock: {result:?}"),
        started = tokio::time::timeout_at(deadline, acquiring.recv()) => {
            started.unwrap().expect("migration must enter BEGIN IMMEDIATE");
        }
    }
    writer.commit().await.unwrap();
    assert_eq!(migration.await, Err(MigrationFailure::UnrecognizedLedger));
    let objects: Vec<String> =
        sqlx::query_scalar("SELECT name FROM sqlite_schema WHERE name NOT GLOB 'sqlite_*'")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(objects, ["other_application"]);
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
    let sqlite_fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    let pool = connect(sqlite_fixture.url()).await.unwrap();
    let original: i32 = sqlx::query_scalar("PRAGMA busy_timeout")
        .fetch_one(&pool)
        .await
        .unwrap();

    migrate(
        &pool,
        Some(Instant::now() + crate::MIGRATION_STARTUP_BUDGET),
    )
    .await
    .unwrap();

    let mut connection = pool.acquire().await.unwrap();
    let current: i32 = sqlx::query_scalar("PRAGMA busy_timeout")
        .fetch_one(&mut *connection)
        .await
        .unwrap();
    let version: i64 = sqlx::query_scalar("SELECT max(version) FROM _sqlx_migrations")
        .fetch_one(&mut *connection)
        .await
        .unwrap();
    assert_eq!(version, MIGRATIONS.iter().last().unwrap().version);
    assert_eq!(current, original);
}
