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
    use std::time::Duration;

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
