use super::*;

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
        open_ledger(url.as_str(), None).await,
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

    let prefix = Migrator {
        migrations: MIGRATIONS
            .iter()
            .take(MIGRATIONS.iter().count() - 1)
            .cloned()
            .collect::<Vec<_>>()
            .into(),
        ..Migrator::DEFAULT
    };
    migrate_with(&pool, &prefix, None).await.unwrap();
    sqlx::raw_sql(
        "CREATE TABLE upgrade_fixture (id INTEGER); INSERT INTO upgrade_fixture VALUES (42)",
    )
    .execute(&pool)
    .await
    .unwrap();

    for _ in 0..2 {
        let opened = open_ledger(
            url.as_str(),
            Some(Instant::now() + std::time::Duration::from_secs(10)),
        )
        .await
        .unwrap();
        let row: (i32, i64) = sqlx::query_as(
            "SELECT id, (SELECT count(*) FROM _sqlx_migrations) FROM upgrade_fixture",
        )
        .fetch_one(&opened)
        .await
        .unwrap();
        assert_eq!(row, (42, MIGRATIONS.iter().count() as i64));
        opened.close().await;
    }

    sqlx::query("CREATE SCHEMA azami_guard_empty")
        .execute(&setup)
        .await
        .unwrap();
    let mut shadowed = url::Url::parse(&base).unwrap();
    shadowed.query_pairs_mut().append_pair(
        "options",
        "-c search_path=azami_guard_empty,azami_guard_fixture",
    );
    assert!(matches!(
        open_ledger(shadowed.as_str(), None).await,
        Err(StorageError::Migrate(
            _,
            MigrationFailure::UnrecognizedLedger
        ))
    ));
    let empty: bool =
        sqlx::query_scalar("SELECT to_regclass('azami_guard_empty._sqlx_migrations') IS NULL")
            .fetch_one(&setup)
            .await
            .unwrap();
    assert!(empty);

    sqlx::query(
        "UPDATE _sqlx_migrations SET checksum = decode(repeat('00', 48), 'hex') WHERE version = 1",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert!(matches!(
        open_ledger(url.as_str(), None).await,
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
    sqlx::raw_sql("DROP SCHEMA azami_guard_empty; DROP SCHEMA azami_guard_fixture CASCADE")
        .execute(&setup)
        .await
        .unwrap();
}
