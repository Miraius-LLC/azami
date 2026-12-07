use crate::{MigrationFailure, compatibility};
use sqlx::SqlitePool;
use sqlx::migrate::Migrator;
use tokio::time::Instant;

static MIGRATIONS: Migrator = sqlx::migrate!("./migrations/sqlite");

#[expect(
    clippy::disallowed_methods,
    reason = "The SQLite adapter owns its pool."
)]
pub(super) async fn connect(url: &str) -> Result<SqlitePool, sqlx::Error> {
    SqlitePool::connect(url).await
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
    // Hold the file's write lock throughout inspection and migration.
    let mut transaction = pool
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(|_| MigrationFailure::Apply)?;
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT name FROM sqlite_schema
         WHERE type IN ('table', 'view') AND name NOT GLOB 'sqlite_*'",
    )
    .fetch_all(&mut *transaction)
    .await
    .map_err(|_| MigrationFailure::Apply)?;
    let relations = compatibility::Relations::classify(&tables, migrations);
    if relations.history_exists {
        let (malformed, missing_event_table): (bool, bool) = sqlx::query_as(
            "SELECT EXISTS (SELECT 1 FROM _sqlx_migrations
             WHERE typeof(version) != 'integer' OR typeof(checksum) != 'blob'
                OR typeof(success) != 'integer' OR success != 1),
             EXISTS (SELECT 1 FROM _sqlx_migrations WHERE version = ?)
                AND NOT EXISTS (SELECT 1 FROM sqlite_schema
                                WHERE type = 'table' AND name = 'azami_ledger_events')",
        )
        .bind(compatibility::SQLITE_LEDGER_EVENTS_VERSION)
        .fetch_one(&mut *transaction)
        .await
        .map_err(|_| MigrationFailure::InvalidHistory)?;
        if malformed {
            return Err(MigrationFailure::InvalidHistory);
        }
        if missing_event_table {
            return Err(MigrationFailure::IncompleteSchema);
        }
    }
    let metadata = if relations.metadata_exists {
        Some(
            sqlx::query_as(
                "SELECT CASE WHEN typeof(singleton) = 'integer' THEN singleton ELSE 0 END,
                CASE WHEN typeof(minimum_generation) = 'integer' THEN minimum_generation ELSE 0 END
         FROM azami_ledger_compatibility LIMIT 2",
            )
            .fetch_all(&mut *transaction)
            .await
            .map_err(|_| MigrationFailure::InvalidMetadata)?,
        )
    } else {
        None
    };

    let plan = compatibility::plan(
        &mut *transaction,
        crate::Backend::Sqlite,
        migrations,
        &relations,
        metadata,
        deadline,
    )
    .await?;
    compatibility::apply::<sqlx::Sqlite>(&mut transaction, migrations, plan).await?;
    transaction
        .commit()
        .await
        .map_err(|_| MigrationFailure::Apply)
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
async fn rejects_a_restore_missing_the_applied_ledger_table() {
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("restored.sqlite");
    let pool = connect(&format!("sqlite://{}?mode=rwc", database.display()))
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
        let failure = migrate(&pool, deadline)
            .await
            .expect_err("an applied ledger migration must have its table");
        assert_eq!(failure.code(), "ledger_schema_incomplete");
    }
    let recorded: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM _sqlx_migrations WHERE version = 2")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(recorded, 1);
}
