use crate::{MigrationFailure, compatibility};
use sqlx::migrate::Migrator;
use sqlx::{Sqlite, SqlitePool, Transaction};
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
    match validate_and_apply(&mut transaction, migrations, deadline).await {
        Ok(()) => transaction
            .commit()
            .await
            .map_err(|_| MigrationFailure::Apply),
        Err(failure) => {
            // Release the SQLite writer before returning a migration rejection.
            transaction
                .rollback()
                .await
                .map_err(|_| MigrationFailure::Apply)?;
            Err(failure)
        }
    }
}

async fn validate_and_apply(
    transaction: &mut Transaction<'_, Sqlite>,
    migrations: &Migrator,
    deadline: Option<Instant>,
) -> Result<(), MigrationFailure> {
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT name FROM sqlite_schema
         WHERE type IN ('table', 'view') AND name NOT GLOB 'sqlite_*'",
    )
    .fetch_all(&mut **transaction)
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
        .fetch_one(&mut **transaction)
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
            .fetch_all(&mut **transaction)
            .await
            .map_err(|_| MigrationFailure::InvalidMetadata)?,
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
    compatibility::apply::<Sqlite>(transaction, migrations, plan).await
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
