use super::*;
use crate::MigrationMode;
use sqlx::migrate::{Migration, MigrationType};

fn url(path: &Path) -> String {
    format!("sqlite://{}?mode=rwc", path.display())
}

#[tokio::test]
async fn refuses_unknown_file_and_orphan_journal_without_writing() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("ledger");
    let journal = directory.path().join("ledger-journal");
    let url = url(&path);
    fs::write(&journal, b"detached journal").unwrap();
    assert!(matches!(
        open_ledger(&url, None).await,
        Err(StorageError::Migrate(
            _,
            MigrationFailure::UnrecognizedLedger
        ))
    ));
    assert!(!path.exists());
    assert_eq!(fs::read(&journal).unwrap(), b"detached journal");
    fs::remove_file(journal).unwrap();

    let legacy = connect(&url).await.unwrap();
    migrate(&legacy, None).await.unwrap();
    legacy.close().await;
    let before = fs::read(&path).unwrap();
    for mode in [
        MigrationMode::Explicit,
        MigrationMode::Startup {
            budget: std::time::Duration::from_secs(10),
        },
    ] {
        assert!(matches!(
            crate::Storage::open_ledger(&url, mode).await,
            Err(StorageError::Migrate(
                _,
                MigrationFailure::UnrecognizedLedger
            ))
        ));
    }
    assert_eq!(fs::read(&path).unwrap(), before);
}

#[tokio::test]
async fn interrupted_initialization_does_not_publish_and_upgrade_preserves_data() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("ledger");
    let url = url(&path);
    let options = url.parse::<SqliteConnectOptions>().unwrap();
    let mut broken = MIGRATIONS.iter().cloned().collect::<Vec<_>>();
    let last = broken.last_mut().unwrap();
    *last = Migration::new(
        last.version,
        "interrupted fixture".into(),
        MigrationType::Simple,
        sqlx::SqlStr::from_static("SELECT * FROM absent_ledger_fixture"),
        false,
    );
    let broken = Migrator {
        migrations: broken.into(),
        ..Migrator::DEFAULT
    };
    assert!(
        initialize_file(&path, &options, &broken, None)
            .await
            .is_err()
    );
    assert!(!path.exists());

    let prefix = Migrator {
        migrations: MIGRATIONS
            .iter()
            .take(MIGRATIONS.iter().count() - 1)
            .cloned()
            .collect::<Vec<_>>()
            .into(),
        ..Migrator::DEFAULT
    };
    initialize_file(&path, &options, &prefix, None)
        .await
        .unwrap();
    let old = connect(&url).await.unwrap();
    let guard = LedgerFile::inspect(path.clone()).unwrap();
    assert!(matches!(
        initialize_file(&path, &options, &prefix, None).await,
        Err(MigrationFailure::LedgerTargetChanged)
    ));
    guard.verify().unwrap();
    sqlx::raw_sql(
        "CREATE TABLE upgrade_fixture (id INTEGER); INSERT INTO upgrade_fixture VALUES (42)",
    )
    .execute(&old)
    .await
    .unwrap();
    old.close().await;
    let upgraded = open_ledger(
        &url,
        Some(Instant::now() + std::time::Duration::from_secs(10)),
    )
    .await
    .unwrap();
    let value: i32 = sqlx::query_scalar("SELECT id FROM upgrade_fixture")
        .fetch_one(&upgraded)
        .await
        .unwrap();
    assert_eq!(value, 42);
    let migrations: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM _sqlx_migrations")
        .fetch_one(&upgraded)
        .await
        .unwrap();
    assert_eq!(migrations as usize, MIGRATIONS.iter().count());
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
async fn hot_journal_recovers_only_a_recognized_file() {
    for recognized in [false, true] {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("ledger");
        let url = url(&path);
        let pool = if recognized {
            open_ledger(&url, None).await.unwrap()
        } else {
            connect(&url).await.unwrap()
        };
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
        let before = fs::read(&path).unwrap();
        let journal_before = fs::read(&journal).unwrap();
        assert_eq!(
            &journal_before[..8],
            &[0xd9, 0xd5, 0x05, 0xf9, 0x20, 0xa1, 0x63, 0xd7]
        );
        let reopened = open_ledger(&url, None).await;
        if recognized {
            let reopened = reopened.unwrap();
            let count: i64 = sqlx::query_scalar("SELECT count(*) FROM recovery_fixture")
                .fetch_one(&reopened)
                .await
                .unwrap();
            assert_eq!(count, 0);
            assert!(!journal.exists());
        } else {
            assert!(matches!(
                reopened,
                Err(StorageError::Migrate(
                    _,
                    MigrationFailure::UnrecognizedLedger
                ))
            ));
            assert_eq!(fs::read(&path).unwrap(), before);
            assert_eq!(fs::read(journal).unwrap(), journal_before);
        }
    }
}
