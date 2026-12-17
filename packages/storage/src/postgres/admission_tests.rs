use super::*;
use crate::{MigrationMode, Storage, StorageError};
use std::time::Duration;

const STARTUP: MigrationMode = MigrationMode::Startup {
    budget: Duration::from_secs(10),
};

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_guard_refuses_unknown_targets_and_restarts_then_upgrades() {
    let base = test_postgres_url("AZAMI_TEST_POSTGRES_URL").unwrap();
    let mut url = url::Url::parse(&base).unwrap();
    url.query_pairs_mut()
        .append_pair("options", "-c search_path=azami_guard_fixture");
    let setup = connect(&base).await.unwrap();
    sqlx::query("CREATE SCHEMA azami_guard_fixture")
        .execute(&setup)
        .await
        .unwrap();
    let pool = connect(url.as_str()).await.unwrap();
    sqlx::raw_sql("CREATE TABLE unrelated (id INTEGER); INSERT INTO unrelated VALUES (42)")
        .execute(&pool)
        .await
        .unwrap();
    assert!(matches!(
        Storage::open_ledger(url.as_str(), MigrationMode::Explicit).await,
        Err(StorageError::Migrate(
            _,
            MigrationFailure::UnrecognizedLedger
        ))
    ));
    let after: (i32, bool) =
        sqlx::query_as("SELECT id, to_regclass('_sqlx_migrations') IS NULL FROM unrelated")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(after, (42, true));
    sqlx::query("DROP TABLE unrelated")
        .execute(&pool)
        .await
        .unwrap();

    let through = |version| Migrator {
        migrations: MIGRATIONS
            .iter()
            .filter(|migration| migration.version <= version)
            .cloned()
            .collect::<Vec<_>>()
            .into(),
        ..Migrator::DEFAULT
    };
    migrate_with(&pool, &through(7), None).await.unwrap();
    sqlx::raw_sql(
        "CREATE TABLE upgrade_fixture (id INTEGER); INSERT INTO upgrade_fixture VALUES (42)",
    )
    .execute(&pool)
    .await
    .unwrap();

    migrate_with(
        &pool,
        &through(8),
        Some(Instant::now() + Duration::from_secs(10)),
    )
    .await
    .unwrap();
    assert!(matches!(
        Storage::open_ledger(url.as_str(), STARTUP).await,
        Err(StorageError::Migrate(
            _,
            MigrationFailure::RequiresMigration
        ))
    ));
    let after_refusal: (i32, i64, bool) = sqlx::query_as(
        "SELECT id, (SELECT MAX(version) FROM _sqlx_migrations),
         to_regclass('azami_ledger_events_task_reference') IS NULL FROM upgrade_fixture",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(after_refusal, (42, 8, true));

    Storage::open_ledger(url.as_str(), MigrationMode::Explicit)
        .await
        .unwrap();
    for _ in 0..2 {
        let opened = Storage::open_ledger(url.as_str(), STARTUP).await.unwrap();
        assert!(opened.is_reachable().await);
        let row: (i32, i64) = sqlx::query_as(
            "SELECT id, (SELECT count(*) FROM _sqlx_migrations) FROM upgrade_fixture",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(row, (42, MIGRATIONS.iter().count() as i64));
    }

    sqlx::query(
        "UPDATE _sqlx_migrations SET checksum = decode(repeat('00', 48), 'hex') WHERE version = 1",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert!(matches!(
        Storage::open_ledger(url.as_str(), MigrationMode::Explicit).await,
        Err(StorageError::Migrate(_, MigrationFailure::InvalidHistory))
    ));
    let retained: (i32, bool) = sqlx::query_as(
        "SELECT id, (SELECT checksum = decode(repeat('00', 48), 'hex')
         FROM _sqlx_migrations WHERE version = 1) FROM upgrade_fixture",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(retained, (42, true));
    pool.close().await;
    sqlx::query("DROP SCHEMA azami_guard_fixture CASCADE")
        .execute(&setup)
        .await
        .unwrap();
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_guard_initializes_current_schema_once_without_touching_later_schema() {
    let base = test_postgres_url("AZAMI_TEST_POSTGRES_URL").unwrap();
    let control = connect(&base).await.unwrap();
    sqlx::raw_sql("CREATE SCHEMA guard_current; CREATE SCHEMA guard_later;")
        .execute(&control)
        .await
        .unwrap();

    let with_path = |path: &str| {
        let mut url = url::Url::parse(&base).unwrap();
        url.query_pairs_mut()
            .append_pair("options", &format!("-csearch_path={path}"));
        url
    };
    let later_url = with_path("guard_later");
    Storage::open_ledger(later_url.as_str(), MigrationMode::Explicit)
        .await
        .unwrap();
    let later = connect(later_url.as_str()).await.unwrap();
    let history_query =
        "SELECT version, checksum, installed_on::text FROM _sqlx_migrations ORDER BY version";
    let expected: Vec<(i64, Vec<u8>, String)> = sqlx::query_as(history_query)
        .fetch_all(&later)
        .await
        .unwrap();

    let current_url = with_path("guard_current,guard_later");
    let (first, second) = tokio::join!(
        Storage::open_ledger(current_url.as_str(), STARTUP),
        Storage::open_ledger(current_url.as_str(), STARTUP),
    );
    assert!(first.unwrap().is_reachable().await);
    assert!(second.unwrap().is_reachable().await);
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM guard_current._sqlx_migrations")
        .fetch_one(&control)
        .await
        .unwrap();
    assert_eq!(count, MIGRATIONS.iter().count() as i64);
    let retained: Vec<(i64, Vec<u8>, String)> = sqlx::query_as(history_query)
        .fetch_all(&later)
        .await
        .unwrap();
    assert_eq!(retained, expected);
    sqlx::raw_sql("DROP SCHEMA guard_current CASCADE; DROP SCHEMA guard_later CASCADE;")
        .execute(&control)
        .await
        .unwrap();
}
