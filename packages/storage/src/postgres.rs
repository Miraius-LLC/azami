use crate::{MigrationFailure, compatibility};
use sqlx::migrate::{Migrate, Migrator};
use sqlx::{Connection, PgConnection, PgPool};
use tokio::time::Instant;

static MIGRATIONS: Migrator = sqlx::migrate!("./migrations/postgres");

#[expect(
    clippy::disallowed_methods,
    reason = "The PostgreSQL adapter owns its pool."
)]
pub(super) async fn connect(url: &str) -> Result<PgPool, sqlx::Error> {
    PgPool::connect(url).await
}

/// Serialize ledger writes until the caller's PostgreSQL transaction ends.
pub(super) async fn lock_ledger_writer(connection: &mut PgConnection) -> Result<(), sqlx::Error> {
    // This two-integer key is separate from SQLx's migration session lock.
    sqlx::query("SELECT pg_advisory_xact_lock(1096433997, 1)")
        .execute(connection)
        .await?;
    Ok(())
}

pub(super) async fn migrate(
    pool: &PgPool,
    deadline: Option<Instant>,
) -> Result<(), MigrationFailure> {
    migrate_with(pool, &MIGRATIONS, deadline).await
}

async fn migrate_with(
    pool: &PgPool,
    migrations: &Migrator,
    deadline: Option<Instant>,
) -> Result<(), MigrationFailure> {
    let mut connection = pool.acquire().await.map_err(|_| MigrationFailure::Apply)?;
    // Use SQLx's advisory lock so this path also serializes with pre-contract images.
    // Closing on cancellation or failure releases the session lock.
    connection.close_on_drop();
    connection
        .lock()
        .await
        .map_err(|_| MigrationFailure::Apply)?;
    let mut transaction = connection
        .begin()
        .await
        .map_err(|_| MigrationFailure::Apply)?;
    // Match the runtime writer lock while changing the ledger schema.
    lock_ledger_writer(&mut transaction)
        .await
        .map_err(|_| MigrationFailure::Apply)?;
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT c.relname::text FROM pg_class c
         JOIN pg_namespace n ON n.oid = c.relnamespace
         WHERE n.nspname = current_schema() AND c.relkind IN ('r', 'p', 'v', 'm', 'f', 'S')",
    )
    .fetch_all(&mut *transaction)
    .await
    .map_err(|_| MigrationFailure::Apply)?;
    let relations = compatibility::Relations::classify(&tables, migrations);
    if relations.history_exists {
        let unsuccessful: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM _sqlx_migrations WHERE success IS DISTINCT FROM TRUE)",
        )
        .fetch_one(&mut *transaction)
        .await
        .map_err(|_| MigrationFailure::InvalidHistory)?;
        if unsuccessful {
            return Err(MigrationFailure::InvalidHistory);
        }
    }
    let metadata = if relations.metadata_exists {
        Some(
            sqlx::query_as(
                "SELECT singleton, minimum_generation FROM azami_ledger_compatibility LIMIT 2",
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
        crate::Backend::Postgres,
        migrations,
        &relations,
        metadata,
        deadline,
    )
    .await?;
    compatibility::apply::<sqlx::Postgres>(&mut transaction, migrations, plan).await?;
    transaction
        .commit()
        .await
        .map_err(|_| MigrationFailure::Apply)?;
    connection
        .unlock()
        .await
        .map_err(|_| MigrationFailure::Apply)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MigrationMode, Storage};
    use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
    use std::time::Duration;

    // Use separate schemas so the ignored contract tests can share the CI database.
    #[expect(
        clippy::disallowed_methods,
        reason = "The PostgreSQL storage tests own their isolated pools."
    )]
    async fn schema_pool(options: &PgConnectOptions, schema: &str) -> PgPool {
        PgPoolOptions::new()
            .connect_with(options.clone().options([("search_path", schema)]))
            .await
            .unwrap()
    }

    #[tokio::test]
    #[ignore = "requires the disposable PostgreSQL service supplied by CI"]
    async fn postgres_formation_schema_preserves_the_worker_registration_baseline() {
        let url = std::env::var("AZAMI_TEST_POSTGRES_URL")
            .expect("The PostgreSQL CI step must supply its disposable database URL.");
        let options: PgConnectOptions = url.parse().expect("Expected a PostgreSQL URL");
        let setup = super::connect(&url).await.unwrap();
        sqlx::raw_sql("CREATE SCHEMA azami_schema_fresh; CREATE SCHEMA azami_schema_upgrade")
            .execute(&setup)
            .await
            .unwrap();

        let fresh = schema_pool(&options, "azami_schema_fresh").await;
        let upgrade = schema_pool(&options, "azami_schema_upgrade").await;
        let startup = || Some(Instant::now() + Duration::from_secs(10));
        let baseline = Migrator {
            migrations: MIGRATIONS
                .iter()
                .filter(|migration| migration.version < 3)
                .cloned()
                .collect::<Vec<_>>()
                .into(),
            ..Migrator::DEFAULT
        };

        migrate_with(&upgrade, &baseline, startup()).await.unwrap();
        sqlx::query(
            "INSERT INTO azami_worker_registrations
             (node_id, origin, pairing_expires_at_ms, worker_digest, revoked)
             VALUES ('node-before-upgrade', 'https://localhost', 0, $1, TRUE)",
        )
        .bind(vec![7_u8; 32])
        .execute(&upgrade)
        .await
        .unwrap();

        for pool in [&fresh, &upgrade] {
            migrate(pool, startup()).await.unwrap();

            let history: Vec<(i64, Vec<u8>)> = sqlx::query_as(
                "SELECT version, checksum FROM _sqlx_migrations
                 WHERE version <= 3 AND success ORDER BY version",
            )
            .fetch_all(pool)
            .await
            .unwrap();
            let expected: Vec<_> = MIGRATIONS
                .iter()
                .filter(|migration| migration.version <= 3)
                .map(|migration| (migration.version, migration.checksum.to_vec()))
                .collect();
            assert_eq!(history, expected);
            let minimum: i64 =
                sqlx::query_scalar("SELECT minimum_generation FROM azami_ledger_compatibility")
                    .fetch_one(pool)
                    .await
                    .unwrap();
            assert_eq!(minimum, 1);
            let tables: Vec<String> = sqlx::query_scalar(
                "SELECT table_name::text
                 FROM information_schema.tables
                 WHERE table_schema = current_schema()
                   AND table_name IN ('azami_ledger_events', 'azami_ledger_command_results',
                                      'azami_ledger_readers', 'azami_ledger_active_events',
                                      'azami_report_content')
                 ORDER BY table_name",
            )
            .fetch_all(pool)
            .await
            .unwrap();
            assert_eq!(tables.len(), 5);
        }

        let registration: (String, Vec<u8>, bool) = sqlx::query_as(
            "SELECT origin, worker_digest, revoked FROM azami_worker_registrations
             WHERE node_id = 'node-before-upgrade'",
        )
        .fetch_one(&upgrade)
        .await
        .unwrap();
        assert_eq!(
            registration,
            ("https://localhost".to_owned(), vec![7; 32], true)
        );
        migrate_with(&upgrade, &baseline, startup())
            .await
            .expect("A generation-1 reader can start after the additive migration");
    }

    #[tokio::test]
    #[ignore = "requires the disposable PostgreSQL service supplied by CI"]
    async fn connects_and_migrates_postgres() {
        let url = std::env::var("AZAMI_TEST_POSTGRES_URL")
            .expect("The PostgreSQL CI step must supply its disposable database URL.");
        let storage = Storage::connect(&url).await.unwrap();
        let crate::Pool::Postgres(pool) = &storage.pool else {
            panic!("The CI database URL must select the PostgreSQL adapter.");
        };
        crate::migration_tests::ledger_cases!(pool, &MIGRATIONS, migrate_with);
        storage
            .migrate(MigrationMode::Startup {
                budget: Duration::from_secs(10),
            })
            .await
            .expect_err("Malformed metadata must prevent readiness");
    }
}
