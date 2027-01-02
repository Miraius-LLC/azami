use super::*;
use crate::{MigrationMode, Storage};
use std::{fs, path::Path};

/// Stop a hung test. A correct run finishes long before this. The limit stays below the
/// product's 30-second sweep, which could otherwise stand in for a lost signal.
const HANG_GUARD: std::time::Duration = std::time::Duration::from_secs(20);

fn url(path: &Path) -> String {
    format!("sqlite://{}?mode=rwc", path.display())
}

#[tokio::test]
async fn admission_refuses_unknown_and_mismatched_ledgers_without_migration_writes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("ledger");
    let url = url(&path);
    let pool = connect(&url).await.unwrap();
    sqlx::raw_sql("CREATE TABLE unrelated (id INTEGER); INSERT INTO unrelated VALUES (42)")
        .execute(&pool)
        .await
        .unwrap();
    pool.close().await;
    let before = fs::read(&path).unwrap();
    assert!(matches!(
        Storage::open_ledger(&url, MigrationMode::Explicit).await,
        Err(StorageError::Migrate(
            _,
            MigrationFailure::UnrecognizedLedger
        ))
    ));
    assert_eq!(fs::read(&path).unwrap(), before);

    let mut connection = SqliteConnection::connect(&url).await.unwrap();
    sqlx::raw_sql(
        "CREATE TABLE _sqlx_migrations (version BIGINT PRIMARY KEY, checksum BLOB, success INTEGER);
         INSERT INTO _sqlx_migrations VALUES (1, zeroblob(48), 1), (2, zeroblob(48), 1);",
    )
    .execute(&mut connection)
    .await
    .unwrap();
    let foreign_history = fs::read(&path).unwrap();
    assert!(matches!(
        Storage::open_ledger(&url, MigrationMode::Explicit).await,
        Err(StorageError::Migrate(
            _,
            MigrationFailure::IncompatibleGeneration
        ))
    ));
    assert_eq!(fs::read(&path).unwrap(), foreign_history);
    sqlx::query("DROP TABLE _sqlx_migrations")
        .execute(&mut connection)
        .await
        .unwrap();
    sqlx::query("DROP TABLE unrelated")
        .execute(&mut connection)
        .await
        .unwrap();
    connection.close().await.unwrap();
    drop(
        Storage::open_ledger(&url, MigrationMode::Explicit)
            .await
            .unwrap(),
    );
    let mut connection = SqliteConnection::connect(&url).await.unwrap();
    sqlx::query("UPDATE _sqlx_migrations SET checksum = zeroblob(48) WHERE version = 1")
        .execute(&mut connection)
        .await
        .unwrap();
    connection.close().await.unwrap();
    let before = fs::read(&path).unwrap();
    assert!(matches!(
        Storage::open_ledger(&url, MigrationMode::Explicit).await,
        Err(StorageError::Migrate(_, MigrationFailure::InvalidHistory))
    ));
    assert_eq!(fs::read(&path).unwrap(), before);

    let foreign = dir.path().join("foreign");
    fs::write(&foreign, b"not a database").unwrap();
    assert!(matches!(
        Storage::open_ledger(&self::url(&foreign), MigrationMode::Explicit).await,
        Err(StorageError::Migrate(
            _,
            MigrationFailure::UnrecognizedLedger
        ))
    ));
    assert_eq!(fs::read(foreign).unwrap(), b"not a database");
}

const CRASH_FILE: &str = "AZAMI_TEST_STARTUP_HOT_JOURNAL";

#[tokio::test]
async fn spill_then_exit() {
    let Some(path) = std::env::var_os(CRASH_FILE) else {
        return;
    };
    let mut connection = SqliteConnection::connect(&url(Path::new(&path)))
        .await
        .unwrap();
    sqlx::raw_sql(
        "PRAGMA journal_mode = DELETE; PRAGMA synchronous = FULL; PRAGMA cache_size = 2;
         BEGIN IMMEDIATE; INSERT INTO recovery_fixture VALUES (zeroblob(1048576));",
    )
    .execute(&mut connection)
    .await
    .unwrap();
    std::process::exit(0);
}

#[tokio::test]
async fn admission_recovers_hot_journal_before_checking_history() {
    for recognized in [false, true] {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("ledger");
        let url = url(&path);
        let pool = connect(&url).await.unwrap();
        if recognized {
            migrate(&pool, None).await.unwrap();
        }
        sqlx::query("CREATE TABLE recovery_fixture (payload BLOB)")
            .execute(&pool)
            .await
            .unwrap();
        pool.close().await;
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "sqlite::admission_tests::spill_then_exit"])
            .env(CRASH_FILE, &path)
            .output()
            .unwrap();
        assert!(child.status.success(), "{child:?}");
        let journal = path.with_file_name("ledger-journal");
        assert_eq!(
            &fs::read(&journal).unwrap()[..8],
            &[0xd9, 0xd5, 0x05, 0xf9, 0x20, 0xa1, 0x63, 0xd7]
        );

        let reopened = Storage::open_ledger(&url, MigrationMode::Explicit).await;
        if recognized {
            reopened.unwrap();
        } else {
            assert!(matches!(
                reopened,
                Err(StorageError::Migrate(
                    _,
                    MigrationFailure::UnrecognizedLedger
                ))
            ));
        }
        assert!(!journal.exists());
        let pool = connect(&url).await.unwrap();
        let count: i64 = sqlx::query_scalar("SELECT count(*) FROM recovery_fixture")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(count, 0);
        let history: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM sqlite_schema WHERE name = '_sqlx_migrations'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(history, i64::from(recognized));
    }
}

#[tokio::test]
async fn baseline_rejects_damaged_schema_seed_and_history_without_changes() {
    for (statement, failure) in [
        (
            "DROP TABLE azami_report_content",
            MigrationFailure::IncompleteSchema,
        ),
        (
            "DROP TRIGGER azami_team_name_released",
            MigrationFailure::IncompleteSchema,
        ),
        (
            "DELETE FROM azami_enrollment_control",
            MigrationFailure::IncompleteSchema,
        ),
        (
            "DELETE FROM azami_message_body_usage",
            MigrationFailure::IncompleteSchema,
        ),
        (
            "UPDATE _sqlx_migrations SET checksum = zeroblob(48)",
            MigrationFailure::InvalidHistory,
        ),
        (
            "DELETE FROM _sqlx_migrations",
            MigrationFailure::InvalidHistory,
        ),
    ] {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("ledger");
        let address = url(&path);
        let pool = connect(&address).await.unwrap();
        migrate(&pool, None).await.unwrap();
        sqlx::query(statement).execute(&pool).await.unwrap();
        pool.close().await;
        let before = fs::read(&path).unwrap();
        for mode in [
            MigrationMode::Explicit,
            MigrationMode::Startup {
                budget: crate::MIGRATION_STARTUP_BUDGET,
            },
        ] {
            assert_eq!(
                Storage::open_ledger(&address, mode).await.err(),
                Some(StorageError::Migrate(Backend::Sqlite, failure)),
                "{statement}"
            );
            assert_eq!(fs::read(&path).unwrap(), before);
        }
    }
}

#[tokio::test]
async fn baseline_reopens_with_updated_seed_values_after_fresh_lock_wait() {
    let directory = tempfile::tempdir().unwrap();
    let address = url(&directory.path().join("ledger"));
    let pool = connect(&address).await.unwrap();
    let holder = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
    let budget = crate::MIGRATION_STARTUP_BUDGET;
    let startup = MigrationMode::Startup { budget };
    let deadline = Instant::now() + budget;
    let open = async {
        tokio::join!(
            Storage::open_ledger(&address, startup),
            Storage::open_ledger(&address, startup),
        )
    };
    use crate::writer_diagnostics::TEST_WRITER_ACQUIRING;
    let acquiring = std::sync::Arc::new(tokio::sync::Notify::new());
    let open = TEST_WRITER_ACQUIRING.scope(std::sync::Arc::clone(&acquiring), open);
    tokio::pin!(open);
    tokio::select! {
        biased;
        _ = &mut open => panic!("startup finished while locked"),
        started = tokio::time::timeout_at(deadline, acquiring.notified()) => {
            started.expect("the first startup must enter BEGIN IMMEDIATE");
        }
    }
    holder.rollback().await.unwrap();
    let (first, second) = open.await;
    assert!(first.unwrap().is_reachable().await);
    assert!(second.unwrap().is_reachable().await);
    let versions: Vec<i64> = sqlx::query_scalar("SELECT version FROM _sqlx_migrations")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(versions, [1]);
    sqlx::raw_sql(
        "UPDATE azami_enrollment_control SET recovery = 1;
        UPDATE azami_message_body_usage SET bytes = 100 WHERE team = '' AND member = ''",
    )
    .execute(&pool)
    .await
    .unwrap();
    Storage::open_ledger(&address, MigrationMode::Explicit)
        .await
        .unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT bytes FROM azami_message_body_usage")
            .fetch_one(&pool)
            .await
            .unwrap(),
        100
    );
}

#[tokio::test]
async fn startup_allows_a_writer_to_commit_during_a_ledger_read() {
    for options in ["", "&cache=shared"] {
        assert_startup_reader_allows_commit(options).await;
    }
}

async fn assert_startup_reader_allows_commit(options: &str) {
    let directory = tempfile::tempdir().unwrap();
    let database = url(&directory.path().join("concurrent.sqlite"));
    let startup = MigrationMode::Startup {
        budget: crate::MIGRATION_STARTUP_BUDGET,
    };
    let storage = Storage::open_ledger(&format!("{database}{options}"), startup)
        .await
        .unwrap();
    let crate::Pool::Sqlite(pool) = &storage.pool else {
        panic!("expected SQLite storage");
    };
    let mut reader = pool.begin().await.unwrap();
    const READ: &str = "SELECT COUNT(*) FROM azami_message_body_usage";
    let before: i64 = sqlx::query_scalar(READ)
        .fetch_one(&mut *reader)
        .await
        .unwrap();

    let mut writer = pool.begin().await.unwrap();
    sqlx::query("DELETE FROM azami_message_body_usage WHERE team = '' AND member = ''")
        .execute(&mut *writer)
        .await
        .unwrap();
    writer.commit().await.unwrap();
    let snapshot: i64 = sqlx::query_scalar(READ)
        .fetch_one(&mut *reader)
        .await
        .unwrap();
    assert_eq!(snapshot, before);
    reader.commit().await.unwrap();
    let after: i64 = sqlx::query_scalar(READ).fetch_one(pool).await.unwrap();
    assert_eq!(after, before - 1);
    let mode: String = sqlx::query_scalar("PRAGMA journal_mode")
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(mode, "wal");
}

#[tokio::test]
async fn startup_leaves_a_rejected_sqlite_journal_unchanged() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("rejected.sqlite");
    let database = url(&path);
    let pool = connect(&database).await.unwrap();
    sqlx::query("CREATE TABLE unrelated (id INTEGER)")
        .execute(&pool)
        .await
        .unwrap();
    pool.close().await;
    let before = fs::read(&path).unwrap();
    assert!(matches!(
        Storage::open_ledger(
            &database,
            MigrationMode::Startup {
                budget: crate::MIGRATION_STARTUP_BUDGET
            }
        )
        .await,
        Err(StorageError::Migrate(
            _,
            MigrationFailure::UnrecognizedLedger
        ))
    ));
    assert_eq!(fs::read(&path).unwrap(), before);
    let pool = connect(&database).await.unwrap();
    let mode: String = sqlx::query_scalar("PRAGMA journal_mode")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(mode, "delete");
}

#[tokio::test]
async fn wal_switch_respects_the_existing_deadline_and_restores_the_busy_timeout() {
    let directory = tempfile::tempdir().unwrap();
    let address = url(&directory.path().join("switch.sqlite"));
    // Explicit migration creates a valid current Ledger in rollback journal mode.
    Storage::open_ledger(&address, MigrationMode::Explicit)
        .await
        .unwrap();
    #[expect(
        clippy::disallowed_methods,
        reason = "Keep the same connection for the timeout assertion."
    )]
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect(&address)
        .await
        .unwrap();
    let mut connection = pool.acquire().await.unwrap();
    set_busy_timeout_ms(&mut connection, 1234).await.unwrap();
    sqlx::query("CREATE TEMP TABLE wal_connection_marker (id INTEGER)")
        .execute(&mut *connection)
        .await
        .unwrap();
    drop(connection);

    assert!(matches!(
        enable_wal(&pool, Instant::now()).await,
        Err(StorageError::Migrate(
            Backend::Sqlite,
            MigrationFailure::StartupTimeout
        ))
    ));
    let before: String = sqlx::query_scalar("PRAGMA journal_mode")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(before, "delete");

    enable_wal(&pool, Instant::now() + crate::MIGRATION_STARTUP_BUDGET)
        .await
        .unwrap();
    let mut connection = pool.acquire().await.unwrap();
    let timeout: i32 = sqlx::query_scalar("PRAGMA busy_timeout")
        .fetch_one(&mut *connection)
        .await
        .unwrap();
    let mode: String = sqlx::query_scalar("PRAGMA journal_mode")
        .fetch_one(&mut *connection)
        .await
        .unwrap();
    assert_eq!((mode.as_str(), timeout), ("wal", 1234));
    sqlx::query("SELECT id FROM wal_connection_marker")
        .fetch_all(&mut *connection)
        .await
        .expect("the WAL switch returns the original connection to the pool");
}

#[tokio::test]
async fn a_blocked_wal_switch_cannot_change_the_journal_after_timeout() {
    let directory = tempfile::tempdir().unwrap();
    let address = url(&directory.path().join("blocked.sqlite"));
    let storage = Storage::open_ledger(&address, MigrationMode::Explicit)
        .await
        .unwrap();
    let crate::Pool::Sqlite(holder) = &storage.pool else {
        panic!("expected SQLite")
    };
    let mut reader = holder.begin().await.unwrap();
    sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM azami_ledger_events")
        .fetch_one(&mut *reader)
        .await
        .unwrap();
    let pool = connect(&address).await.unwrap();
    let deadline = Instant::now() + std::time::Duration::from_millis(75);
    assert!(matches!(
        enable_wal(&pool, deadline).await,
        Err(StorageError::Migrate(
            Backend::Sqlite,
            MigrationFailure::StartupTimeout
        ))
    ));
    // The worker must exit while the reader still holds its lock. A switch
    // queued with the normal busy timeout could run after the reader leaves.
    tokio::time::timeout(HANG_GUARD, pool.close())
        .await
        .unwrap();
    reader.commit().await.unwrap();
    let mode: String = sqlx::query_scalar("PRAGMA journal_mode")
        .fetch_one(holder)
        .await
        .unwrap();
    assert_eq!(mode, "delete");
}
