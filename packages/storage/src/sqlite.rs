use crate::writer_diagnostics::{WriterDiagnostics, writer_entry};
use crate::{Backend, ConnectionFailure, MigrationFailure, StorageError, compatibility};
use sqlx::migrate::{Migrate as _, Migrator};
use sqlx::pool::PoolConnection;
use sqlx::{Connection, Sqlite, SqliteConnection, SqlitePool, Transaction};
use tokio::time::Instant;

pub(crate) static BASELINE_MIGRATIONS: Migrator = sqlx::migrate!("./migrations/sqlite");
pub(crate) const MIGRATION_HISTORY_QUERY: &str =
    "SELECT version, checksum, success = 1 AND typeof(success) = 'integer'
         FROM main._sqlx_migrations ORDER BY version";

#[cfg(test)]
pub(crate) static MIGRATIONS: Migrator = sqlx::migrate!("./tests/fixtures/pre-baseline/sqlite");

#[cfg(test)]
mod admission_tests;

#[expect(
    clippy::disallowed_methods,
    reason = "The SQLite adapter owns its pool."
)]
pub(super) async fn connect(url: &str) -> Result<SqlitePool, StorageError> {
    SqlitePool::connect(url).await.map_err(|error| {
        if not_a_database(&error) {
            StorageError::Migrate(Backend::Sqlite, MigrationFailure::UnrecognizedLedger)
        } else {
            StorageError::Connect(Backend::Sqlite, connection_failure(error))
        }
    })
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
    let first = migrate_with_diagnostics(pool, &BASELINE_MIGRATIONS, deadline, diagnostics).await;
    compatibility::reconcile_commit(
        first,
        migrate_with_diagnostics(pool, &BASELINE_MIGRATIONS, deadline, diagnostics),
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
    let failed = |error| compatibility::database_failure(deadline, &error, MigrationFailure::Apply);
    let mut connection =
        compatibility::within_startup(deadline, async { pool.acquire().await.map_err(failed) })
            .await?;
    let mut lease = MigrationConnection {
        connection: &mut connection,
        restore_busy_timeout: None,
    };
    let result = lease.migrate(migrations, deadline, diagnostics).await;
    let result = lease.finish(result, deadline).await;
    close_uncertain_migration_connection(connection, result).await
}

async fn close_uncertain_migration_connection(
    connection: PoolConnection<Sqlite>,
    result: Result<(), MigrationFailure>,
) -> Result<(), MigrationFailure> {
    if matches!(
        result,
        Err(MigrationFailure::StartupTimeout | MigrationFailure::CommitUnconfirmed)
    ) {
        // A timed-out BEGIN may still be running on SQLite's worker.
        // Await close so its cancellation and any rollback finish first.
        let _ = connection.close().await;
    }
    result
}

struct MigrationConnection<'a> {
    connection: &'a mut PoolConnection<Sqlite>,
    restore_busy_timeout: Option<i32>,
}

impl Drop for MigrationConnection<'_> {
    fn drop(&mut self) {
        if self.restore_busy_timeout.is_some() {
            // Cancellation or restoration failure must not leave a changed
            // busy handler in the pool.
            self.connection.close_on_drop();
        }
    }
}

impl MigrationConnection<'_> {
    async fn finish(
        mut self,
        result: Result<(), MigrationFailure>,
        deadline: Option<Instant>,
    ) -> Result<(), MigrationFailure> {
        if matches!(
            result,
            Err(MigrationFailure::StartupTimeout | MigrationFailure::CommitUnconfirmed)
        ) {
            // Close the worker without queuing another PRAGMA behind its work.
            self.connection.close_on_drop();
            return result;
        }
        if let Some(original) = self.restore_busy_timeout {
            set_busy_timeout_ms(self.connection, original)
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
        let failed = |error| migration_connection_failure(deadline, error);
        compatibility::within_startup(deadline, async {
            if deadline.is_some() {
                let timeout = sqlx::query_scalar("PRAGMA busy_timeout")
                    .fetch_one(&mut **self.connection)
                    .await
                    .map_err(failed)?;
                self.restore_busy_timeout = Some(timeout);
                set_busy_timeout(self.connection, deadline).await?;
            }
            Ok(())
        })
        .await?;
        self.migrate_locked(migrations, deadline, diagnostics).await
    }

    async fn migrate_locked(
        &mut self,
        migrations: &Migrator,
        deadline: Option<Instant>,
        diagnostics: &WriterDiagnostics,
    ) -> Result<(), MigrationFailure> {
        let failed = |error| migration_connection_failure(deadline, error);
        // Hold the file's write lock throughout inspection and migration.
        let (mut transaction, writer) = compatibility::within_startup(
            deadline,
            diagnostics.acquire(writer_entry!(), async {
                self.connection
                    .begin_with("BEGIN IMMEDIATE")
                    .await
                    .map_err(failed)
            }),
        )
        .await?;
        let result = compatibility::within_startup(deadline, async {
            validate_and_apply(&mut transaction, migrations, deadline).await?;
            if let Some(original) = self.restore_busy_timeout {
                // COMMIT uses the deployment's usual SQLite busy handling.
                set_busy_timeout_ms(&mut transaction, original)
                    .await
                    .map_err(failed)?;
                self.restore_busy_timeout = None;
            }
            Ok(())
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

fn migration_connection_failure(deadline: Option<Instant>, error: sqlx::Error) -> MigrationFailure {
    if not_a_database(&error) {
        MigrationFailure::UnrecognizedLedger
    } else {
        compatibility::database_failure(deadline, &error, MigrationFailure::Apply)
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

const BASELINE_SCHEMA: &str = include_str!("sqlite_baseline_catalog.txt");

async fn validate_and_apply(
    transaction: &mut Transaction<'_, Sqlite>,
    migrations: &Migrator,
    deadline: Option<Instant>,
) -> Result<(), MigrationFailure> {
    #[cfg(test)]
    if !std::ptr::eq(migrations, &BASELINE_MIGRATIONS) {
        return validate_and_apply_legacy(transaction, migrations, deadline).await;
    }

    let [baseline, successor] = compatibility::migration_plan(migrations, 20, 21)?;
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
        for migration in [baseline, successor] {
            set_busy_timeout(transaction, deadline).await?;
            transaction
                .apply(&migrations.table_name, migration)
                .await
                .map_err(|error| {
                    compatibility::migration_error(deadline, error, MigrationFailure::Apply)
                })?;
        }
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
    let current = compatibility::validate_history(&records, [baseline, successor])?;

    let actual = objects
        .iter()
        .filter(|(_, name, _)| name != "_sqlx_migrations")
        .map(|(kind, name, sql)| {
            format!(
                "{kind}\t{name}\t{}",
                sql.split_whitespace().collect::<Vec<_>>().join(" ")
            )
        });
    let actual: std::collections::HashSet<_> = actual.collect();
    let expected = BASELINE_SCHEMA.lines().map(|entry| {
        if current {
            entry
                .replace(
                    " pairing_digest BLOB UNIQUE, pairing_expires_at_ms INTEGER NOT NULL,",
                    "",
                )
                .replace(" static_worker BLOB,", "")
        } else {
            entry.to_owned()
        }
    });
    if !expected.into_iter().all(|entry| actual.contains(&entry)) {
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
    if !current {
        if deadline.is_some() {
            return Err(MigrationFailure::RequiresMigration);
        }
        transaction
            .apply(&migrations.table_name, successor)
            .await
            .map_err(|error| {
                compatibility::migration_error(deadline, error, MigrationFailure::Apply)
            })?;
    }
    Ok(())
}

#[cfg(test)]
async fn validate_and_apply_legacy(
    transaction: &mut Transaction<'_, Sqlite>,
    migrations: &Migrator,
    deadline: Option<Instant>,
) -> Result<(), MigrationFailure> {
    let entries: Vec<(String, bool)> = sqlx::query_as(
        "SELECT name, type = 'table' FROM sqlite_schema
         WHERE name NOT GLOB 'sqlite_*'",
    )
    .fetch_all(&mut **transaction)
    .await
    .map_err(|error| compatibility::database_failure(deadline, &error, MigrationFailure::Apply))?;
    let relations = crate::legacy_migration_fixture::Relations::classify(&entries, migrations);
    if relations.history_exists {
        let malformed: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM _sqlx_migrations
             WHERE typeof(version) != 'integer' OR typeof(checksum) != 'blob'
                OR typeof(success) != 'integer' OR success != 1)",
        )
        .fetch_one(&mut **transaction)
        .await
        .map_err(|error| {
            compatibility::database_failure(deadline, &error, relations.unreadable_history())
        })?;
        if malformed {
            return Err(relations.unreadable_history());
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

    let plan = crate::legacy_migration_fixture::plan(
        &mut **transaction,
        crate::Backend::Sqlite,
        migrations,
        &relations,
        metadata,
        deadline,
    )
    .await?;
    crate::legacy_migration_fixture::apply::<Sqlite>(
        transaction,
        migrations,
        plan,
        deadline,
        move |connection| Box::pin(set_busy_timeout(connection, deadline)),
    )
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
        sqlx::query_scalar("SELECT COUNT(*) FROM _sqlx_migrations WHERE version = 20")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(recorded, 1);
}

#[cfg(test)]
#[tokio::test]
async fn fresh_sqlite_expiry_rolls_back_after_the_first_schema_write() {
    use std::{
        future::{Future, poll_fn},
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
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

    let written = Arc::new(AtomicBool::new(false));
    let paused = Arc::new(Notify::new());
    let rolled_back = Arc::new(Notify::new());
    let (release_write, blocked_write) = mpsc::channel();
    let (release_rollback, blocked_rollback) = mpsc::channel();
    let mut connection = pool.acquire().await.unwrap();
    {
        let mut handle = connection.lock_handle().await.unwrap();
        handle.set_update_hook({
            let written = Arc::clone(&written);
            move |update| {
                // The seed can only be written after CREATE TABLE.
                if update.table == "azami_message_body_usage" {
                    written.store(true, Ordering::Relaxed);
                }
            }
        });
        handle.set_progress_handler(1, {
            let paused = Arc::clone(&paused);
            move || {
                if written.swap(false, Ordering::Relaxed) {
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

    let deadline = Instant::now() + Duration::from_secs(2);
    let migration = migrate(&pool, Some(deadline));
    tokio::pin!(migration);
    tokio::select! {
        result = &mut migration => panic!("migration returned before writing the schema: {result:?}"),
        () = paused.notified() => {}
    }
    tokio::select! {
        result = &mut migration => panic!("migration returned while the write was paused: {result:?}"),
        () = sleep_until(deadline) => {}
    }
    release_write.send(()).unwrap();
    let early_result = tokio::select! {
        biased;
        result = &mut migration => Some(result),
        () = rolled_back.notified() => {
            poll_fn(|cx| Poll::Ready(match migration.as_mut().poll(cx) {
                Poll::Ready(result) => Some(result),
                Poll::Pending => None,
            })).await
        }
    };
    release_rollback.send(()).unwrap();
    assert!(
        early_result.is_none(),
        "migration returned before SQLite finished rollback: {early_result:?}"
    );
    assert_eq!(migration.await, Err(MigrationFailure::StartupTimeout));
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
    let migration = migrate(&pool, Some(Instant::now() + Duration::from_secs(5)));
    tokio::pin!(migration);
    tokio::select! {
        result = &mut migration => panic!("migration completed while the writer held the lock: {result:?}"),
        () = tokio::time::sleep(Duration::from_millis(100)) => {}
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
async fn sqlite_additive_startup_refuses_the_previous_image() {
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
        "SELECT 1",
        false
    );
}

#[cfg(test)]
#[tokio::test]
async fn sqlite_begin_timeout_waits_for_worker_rollback() {
    use crate::writer_diagnostics::tests::{assert_cancelled_acquisition, recorder};
    use std::{
        future::{Future, poll_fn},
        sync::{Arc, mpsc},
        task::Poll,
        time::Duration,
    };
    use tokio::{sync::Notify, time::sleep_until};

    let directory = tempfile::tempdir().unwrap();
    let url = format!(
        "sqlite://{}?mode=rwc",
        directory.path().join("ledger.db").display()
    );
    let pool = connect(&url).await.unwrap();
    let mut observer = SqliteConnection::connect(&url).await.unwrap();
    let writer = observer.begin_with("BEGIN IMMEDIATE").await.unwrap();
    let mut connection = pool.acquire().await.unwrap();
    let original = sqlx::query_scalar("PRAGMA busy_timeout")
        .fetch_one(&mut *connection)
        .await
        .unwrap();
    set_busy_timeout_ms(&mut connection, 5_000).await.unwrap();

    let begin_entered = Arc::new(Notify::new());
    let rollback_entered = Arc::new(Notify::new());
    let (release_begin, blocked_begin) = mpsc::channel();
    let (release_rollback, blocked_rollback) = mpsc::channel();
    {
        let mut handle = connection.lock_handle().await.unwrap();
        let mut first_step = Some(blocked_begin);
        handle.set_progress_handler(1, {
            let begin_entered = Arc::clone(&begin_entered);
            move || {
                if let Some(blocked) = first_step.take() {
                    begin_entered.notify_one();
                    let _ = blocked.recv();
                }
                true
            }
        });
        handle.set_rollback_hook({
            let rollback_entered = Arc::clone(&rollback_entered);
            move || {
                rollback_entered.notify_one();
                let _ = blocked_rollback.recv();
            }
        });
    }

    let (diagnostics, records, _) = recorder(2);
    let deadline = Instant::now() + Duration::from_secs(2);
    let finish = async {
        let mut lease = MigrationConnection {
            connection: &mut connection,
            restore_busy_timeout: Some(original),
        };
        // The worker hook is installed after the startup PRAGMAs so it pauses BEGIN.
        let result = lease
            .migrate_locked(&BASELINE_MIGRATIONS, Some(deadline), &diagnostics)
            .await;
        let result = lease.finish(result, Some(deadline)).await;
        close_uncertain_migration_connection(connection, result).await
    };
    tokio::pin!(finish);
    tokio::select! {
        result = &mut finish => panic!("migration finished before BEGIN: {result:?}"),
        () = begin_entered.notified() => {}
    }
    sleep_until(deadline).await;
    poll_fn(|cx| {
        assert!(
            finish.as_mut().poll(cx).is_pending(),
            "migration returned while BEGIN was paused"
        );
        Poll::Ready(())
    })
    .await;

    // Release the contending writer so the cancelled BEGIN can acquire the lock
    // and SQLx must roll back the transaction it could not acknowledge.
    writer.rollback().await.unwrap();
    release_begin.send(()).unwrap();
    tokio::select! {
        biased;
        result = &mut finish => panic!("migration returned before rolling back BEGIN: {result:?}"),
        () = rollback_entered.notified() => {}
    }
    poll_fn(|cx| {
        assert!(
            finish.as_mut().poll(cx).is_pending(),
            "migration returned during BEGIN rollback"
        );
        Poll::Ready(())
    })
    .await;
    release_rollback.send(()).unwrap();
    assert_eq!(finish.await, Err(MigrationFailure::StartupTimeout));
    assert_cancelled_acquisition(&records, "::migrate_locked");
    observer
        .begin_with("BEGIN IMMEDIATE")
        .await
        .unwrap()
        .rollback()
        .await
        .unwrap();
    let objects: i64 = sqlx::query_scalar("SELECT count(*) FROM sqlite_schema")
        .fetch_one(&mut observer)
        .await
        .unwrap();
    assert_eq!(objects, 0);
}

#[cfg(test)]
#[tokio::test]
async fn sqlite_startup_timeout_closes_without_restoring_the_busy_handler() {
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

    let finish = async {
        let lease = MigrationConnection {
            connection: &mut connection,
            restore_busy_timeout: Some(original),
        };
        let result = lease
            .finish(Err(MigrationFailure::StartupTimeout), Some(Instant::now()))
            .await;
        close_uncertain_migration_connection(connection, result).await
    };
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
        Some(Instant::now() + crate::MIGRATION_STARTUP_BUDGET),
    )
    .await
    .unwrap();

    let mut connection = pool.acquire().await.unwrap();
    let current: i32 = sqlx::query_scalar("PRAGMA busy_timeout")
        .fetch_one(&mut *connection)
        .await
        .unwrap();
    let version: i64 = sqlx::query_scalar("SELECT version FROM _sqlx_migrations")
        .fetch_one(&mut *connection)
        .await
        .unwrap();
    assert_eq!(version, 20);
    assert_eq!(current, original);
}

#[cfg(test)]
#[tokio::test]
async fn sqlite_applies_team_naming_migration_on_an_existing_ledger() {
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
    let startup_deadline = || Some(Instant::now() + std::time::Duration::from_secs(10));
    assert_eq!(
        migrate_with(&pool, &MIGRATIONS, startup_deadline()).await,
        Err(MigrationFailure::RequiresMigration)
    );
    let unchanged: i64 = sqlx::query_scalar("SELECT MAX(version) FROM _sqlx_migrations")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(unchanged, 7);

    let before_task_index = Migrator {
        migrations: MIGRATIONS
            .iter()
            .filter(|migration| migration.version < 13)
            .cloned()
            .collect::<Vec<_>>()
            .into(),
        ..Migrator::DEFAULT
    };
    migrate_with(&pool, &before_task_index, startup_deadline())
        .await
        .unwrap();
    let history: i64 = sqlx::query_scalar("SELECT MAX(version) FROM _sqlx_migrations")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(history, 12);
    let allocated: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM azami_active_team_names")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(allocated, 0);
    let message_notices: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM azami_message_notices")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(message_notices, 0);

    let batch_36 = Migrator {
        migrations: MIGRATIONS
            .iter()
            .filter(|migration| migration.version <= 14)
            .cloned()
            .collect::<Vec<_>>()
            .into(),
        ..Migrator::DEFAULT
    };
    migrate_with(&pool, &batch_36, None).await.unwrap();
    let history = || {
        sqlx::query_as::<_, (i64, Vec<u8>)>(
            "SELECT version, checksum FROM _sqlx_migrations ORDER BY version",
        )
        .fetch_all(&pool)
    };
    let mut expected = history().await.unwrap();
    assert_eq!(expected.last().unwrap().0, 14);
    let rebind = MIGRATIONS
        .iter()
        .find(|migration| migration.version == 15)
        .unwrap();
    expected.push((15, rebind.checksum.to_vec()));
    let through_rebind = Migrator {
        migrations: MIGRATIONS
            .iter()
            .filter(|migration| migration.version <= 15)
            .cloned()
            .collect::<Vec<_>>()
            .into(),
        ..Migrator::DEFAULT
    };
    migrate_with(&pool, &through_rebind, startup_deadline())
        .await
        .unwrap();
    assert_eq!(history().await.unwrap(), expected);

    sqlx::raw_sql(include_str!(
        "../tests/fixtures/sqlite-pre-guide-notices.sql"
    ))
    .execute(&pool)
    .await
    .unwrap();
    let notices = || {
        sqlx::query_as::<_, (String, String, String, String, String, i64, String)>(
            "SELECT command_id, delivery_id, team_id, member_id, node_id, deadline_ms, state
             FROM azami_message_notices ORDER BY command_id",
        )
        .fetch_all(&pool)
    };
    let before = notices().await.unwrap();
    assert_eq!(before.len(), 2);

    assert_eq!(
        migrate_with(&pool, &MIGRATIONS, startup_deadline()).await,
        Err(MigrationFailure::RequiresMigration)
    );
    assert_eq!(history().await.unwrap(), expected);
    let guides = MIGRATIONS
        .iter()
        .find(|migration| migration.version == 16)
        .unwrap();
    expected.push((16, guides.checksum.to_vec()));
    let through_picker = Migrator {
        migrations: MIGRATIONS
            .iter()
            .filter(|migration| migration.version <= 16)
            .cloned()
            .collect::<Vec<_>>()
            .into(),
        ..Migrator::DEFAULT
    };
    migrate_with(&pool, &through_picker, None).await.unwrap();
    assert_eq!(history().await.unwrap(), expected);
    assert!(
        notices().await.unwrap() == before,
        "Existing notices changed"
    );
    let guides_for_existing_notices: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM azami_message_notices WHERE guide_team_name IS NOT NULL",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(guides_for_existing_notices, 0);

    let continuation = MIGRATIONS
        .iter()
        .find(|migration| migration.version == 17)
        .unwrap();
    expected.push((17, continuation.checksum.to_vec()));
    let through_continuation = Migrator {
        migrations: MIGRATIONS
            .iter()
            .filter(|migration| migration.version <= 17)
            .cloned()
            .collect::<Vec<_>>()
            .into(),
        ..Migrator::DEFAULT
    };
    migrate_with(&pool, &through_continuation, startup_deadline())
        .await
        .unwrap();
    assert_eq!(history().await.unwrap(), expected);
    sqlx::query("INSERT INTO azami_worker_registrations (node_id, origin, worker_digest, pairing_expires_at_ms)
                 VALUES ('legacy-node', 'https://legacy.example', $1, 0)")
        .bind(&[37_u8; 32][..]).execute(&pool).await.unwrap();
    assert_eq!(
        migrate_with(&pool, &MIGRATIONS, startup_deadline()).await,
        Err(MigrationFailure::RequiresMigration)
    );
    assert_eq!(history().await.unwrap(), expected);
    let through_enrollment = Migrator {
        migrations: MIGRATIONS
            .iter()
            .filter(|migration| migration.version <= 18)
            .cloned()
            .collect::<Vec<_>>()
            .into(),
        ..Migrator::DEFAULT
    };
    migrate_with(&pool, &through_enrollment, None)
        .await
        .unwrap();
    let enrollment = MIGRATIONS
        .iter()
        .find(|migration| migration.version == 18)
        .unwrap();
    expected.push((18, enrollment.checksum.to_vec()));
    let digest: Vec<u8> = sqlx::query_scalar("SELECT digest FROM azami_enrollment_digests")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(digest, [37; 32]);
    assert_eq!(history().await.unwrap(), expected);
    migrate_with(&pool, &MIGRATIONS, startup_deadline())
        .await
        .unwrap();
    let names = MIGRATIONS
        .iter()
        .find(|migration| migration.version == 19)
        .unwrap();
    expected.push((19, names.checksum.to_vec()));
    assert_eq!(history().await.unwrap(), expected);
    assert_eq!(
        migrate_with(&pool, &through_enrollment, startup_deadline()).await,
        Err(MigrationFailure::IncompatibleGeneration)
    );
    let name: Option<String> = sqlx::query_scalar(
        "SELECT display_name FROM azami_worker_registrations WHERE node_id = 'legacy-node'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(name, None);
}
