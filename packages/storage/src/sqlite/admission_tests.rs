use super::*;
use crate::{MigrationMode, Storage};
use std::{fs, path::Path};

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
         INSERT INTO _sqlx_migrations VALUES (1, zeroblob(48), 1);",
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
    sqlx::query("UPDATE _sqlx_migrations SET checksum = zeroblob(48) WHERE version = 20")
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
async fn baseline_matches_the_previous_schema_and_rejects_it_unchanged() {
    let directory = tempfile::tempdir().unwrap();
    let previous = directory.path().join("previous");
    let base = directory.path().join("baseline");
    let before = connect(&url(&previous)).await.unwrap();
    HISTORICAL_MIGRATIONS.run(&before).await.unwrap();
    let after = connect(&url(&base)).await.unwrap();
    // Model an unconfirmed outcome where the first attempt left an empty destination.
    compatibility::reconcile_commit(
        Err(MigrationFailure::CommitUnconfirmed),
        migrate_with(&after, &MIGRATIONS, None),
    )
    .await
    .unwrap();

    async fn schema(pool: &SqlitePool) -> Vec<(String, String)> {
        let mut definitions: Vec<(String, String)> = sqlx::query_as(
            "SELECT name, sql FROM main.sqlite_schema WHERE sql IS NOT NULL
             AND name NOT IN ('_sqlx_migrations', 'sqlite_sequence') ORDER BY name",
        )
        .fetch_all(pool)
        .await
        .unwrap();
        for (_, sql) in &mut definitions {
            *sql = sql
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .replace("\"azami_message_notices\"", "azami_message_notices")
                .replace(" ,", ",")
                .replace(" )", ")")
                .replace(
                    " pairing_digest BLOB UNIQUE, pairing_expires_at_ms INTEGER NOT NULL,",
                    "",
                )
                .replace(" static_worker BLOB,", "");
        }
        definitions
    }
    assert_eq!(schema(&before).await, schema(&after).await);
    for seed in [
        "SELECT singleton FROM azami_enrollment_control",
        "SELECT bytes FROM azami_message_body_usage WHERE team = '' AND member = ''",
    ] {
        let before: i64 = sqlx::query_scalar(seed).fetch_one(&before).await.unwrap();
        let after: i64 = sqlx::query_scalar(seed).fetch_one(&after).await.unwrap();
        assert_eq!(before, after);
    }
    before.close().await;
    let original = fs::read(&previous).unwrap();
    // Reclassify an already committed destination without simulating a transport failure.
    compatibility::reconcile_commit(
        Err(MigrationFailure::CommitUnconfirmed),
        migrate_with(&after, &MIGRATIONS, None),
    )
    .await
    .unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM _sqlx_migrations")
            .fetch_one(&after)
            .await
            .unwrap(),
        7
    );
    for mode in [
        MigrationMode::Explicit,
        MigrationMode::Startup {
            budget: crate::MIGRATION_STARTUP_BUDGET,
        },
    ] {
        assert_eq!(
            Storage::open_ledger(&url(&previous), mode).await.err(),
            Some(StorageError::Migrate(
                Backend::Sqlite,
                MigrationFailure::IncompatibleGeneration
            )),
        );
        assert_eq!(fs::read(&previous).unwrap(), original);
        Storage::open_ledger(&url(&base), mode).await.unwrap();
    }
}

#[tokio::test]
async fn authentication_retirement_requires_explicit_migration_on_a_baseline_ledger() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("ledger");
    let address = url(&path);
    let pool = connect(&address).await.unwrap();
    let mut tx = pool.begin().await.unwrap();
    tx.ensure_migrations_table("_sqlx_migrations")
        .await
        .unwrap();
    tx.apply("_sqlx_migrations", MIGRATIONS.iter().next().unwrap())
        .await
        .unwrap();
    sqlx::raw_sql(
        "INSERT INTO azami_worker_registrations (node_id, origin, pairing_expires_at_ms, worker_digest, display_name)
         VALUES ('node', 'https://fixture.example', 0, X'0505', 'Fixture');
         INSERT INTO azami_enrollment_retired_static VALUES (X'0709');"
    ).execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
    pool.close().await;

    let original = fs::read(&path).unwrap();
    assert_eq!(
        Storage::open_ledger(
            &address,
            MigrationMode::Startup {
                budget: crate::MIGRATION_STARTUP_BUDGET
            }
        )
        .await
        .err(),
        Some(StorageError::Migrate(
            Backend::Sqlite,
            MigrationFailure::RequiresMigration
        )),
    );
    assert_eq!(fs::read(&path).unwrap(), original);
    Storage::open_ledger(&address, MigrationMode::Explicit)
        .await
        .unwrap();
    let storage = Storage::open_ledger(
        &address,
        MigrationMode::Startup {
            budget: crate::MIGRATION_STARTUP_BUDGET,
        },
    )
    .await
    .unwrap();
    assert!(storage.is_reachable().await);
    let pool = connect(&address).await.unwrap();
    let node: (String, String, Vec<u8>, String) = sqlx::query_as(
        "SELECT node_id, origin, worker_digest, display_name FROM azami_worker_registrations",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        node,
        (
            "node".into(),
            "https://fixture.example".into(),
            vec![5, 5],
            "Fixture".into()
        )
    );
    let retired: Vec<u8> = sqlx::query_scalar("SELECT id FROM azami_enrollment_retired_static")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(retired, [7, 9]);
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
    let startup = MigrationMode::Startup {
        budget: crate::MIGRATION_STARTUP_BUDGET,
    };
    let open = async {
        tokio::join!(
            Storage::open_ledger(&address, startup),
            Storage::open_ledger(&address, startup),
        )
    };
    tokio::pin!(open);
    tokio::select! {
        _ = &mut open => panic!("startup finished while locked"),
        () = tokio::time::sleep(std::time::Duration::from_millis(50)) => {}
    }
    holder.rollback().await.unwrap();
    let (first, second) = open.await;
    assert!(first.unwrap().is_reachable().await);
    assert!(second.unwrap().is_reachable().await);
    let versions: Vec<i64> = sqlx::query_scalar("SELECT version FROM _sqlx_migrations")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(versions, [20, 21, 22, 23, 24, 25, 26]);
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
async fn sqlite_release_suffix_rolls_back_and_retries() {
    let pool = connect("sqlite::memory:").await.unwrap();
    crate::migration_tests::release_suffix_rollback_cases!(&pool, &MIGRATIONS, migrate_with);
}
