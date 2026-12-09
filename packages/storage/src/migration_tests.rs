// Exercise the same contract against both SQL dialects.
macro_rules! ledger_cases {
    ($pool:expr, $migrations:expr, $run:path) => {{
        use crate::MigrationFailure;
        use sqlx::migrate::{Migration, MigrationType, Migrator};
        use std::time::Duration;
        use tokio::time::Instant;

        let pool = $pool;
        let baseline = &Migrator {
            migrations: $migrations
                .iter()
                .filter(|migration| migration.version == 1)
                .cloned()
                .collect::<Vec<_>>()
                .into(),
            ..Migrator::DEFAULT
        };
        let startup = || Some(Instant::now() + Duration::from_secs(10));
        assert_eq!(
            $run(pool, baseline, Some(Instant::now())).await,
            Err(MigrationFailure::RequiresMigration),
        );
        let with_upgrade = |migrations: &Migrator, version, sql| {
            let mut entries: Vec<_> = migrations.iter().cloned().collect();
            entries.push(Migration::new(
                version,
                "add projection".into(),
                MigrationType::Simple,
                sql,
                false,
            ));
            Migrator {
                migrations: entries.into(),
                ..Migrator::DEFAULT
            }
        };

        let unclassified = with_upgrade(
            baseline,
            998,
            sqlx::SqlStr::from_static("CREATE TABLE azami_unclassified (id INTEGER)"),
        );
        let failure = $run(pool, &unclassified, None)
            .await
            .expect_err("explicit migrations need a compatibility policy");
        assert_eq!(failure.code(), "ledger_migration_policy_missing");
        assert!(
            sqlx::query("SELECT id FROM azami_unclassified")
                .fetch_optional(pool)
                .await
                .is_err()
        );

        // Abort after the first migration and new metadata have been written.
        let broken = with_upgrade(
            baseline,
            999,
            sqlx::SqlStr::from_static(
                "CREATE TABLE azami_interrupted (id INTEGER);
             SELECT id FROM azami_nonexistent",
            ),
        );
        assert_eq!(
            $run(pool, &broken, None).await,
            Err(MigrationFailure::Apply)
        );
        $run(pool, baseline, startup())
            .await
            .expect("fresh startup must recover after the failed transaction");
        let minimum: i64 =
            sqlx::query_scalar("SELECT minimum_generation FROM azami_ledger_compatibility")
                .fetch_one(pool)
                .await
                .unwrap();
        assert_eq!(minimum, 1);
        assert!(
            sqlx::query("SELECT id FROM azami_interrupted")
                .fetch_optional(pool)
                .await
                .is_err()
        );

        // Recreate the pre-contract state and retain a row across the upgrade.
        sqlx::query("DROP TABLE azami_ledger_compatibility")
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("CREATE TABLE azami_sample_ledger (id BIGINT NOT NULL)")
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO azami_sample_ledger (id) VALUES (42)")
            .execute(pool)
            .await
            .unwrap();
        let upgrade = with_upgrade(
            baseline,
            999,
            sqlx::SqlStr::from_static("CREATE TABLE azami_new_projection (id BIGINT NOT NULL)"),
        );
        assert_eq!(
            $run(pool, &upgrade, startup()).await,
            Err(MigrationFailure::RequiresMigration),
        );
        assert!(
            sqlx::query("SELECT id FROM azami_new_projection")
                .fetch_optional(pool)
                .await
                .is_err()
        );
        $run(pool, &upgrade, None)
            .await
            .expect("the explicit upgrade must migrate the verified baseline");
        let retained: i64 = sqlx::query_scalar("SELECT id FROM azami_sample_ledger")
            .fetch_one(pool)
            .await
            .unwrap();
        assert_eq!(retained, 42);
        sqlx::query("SELECT id FROM azami_new_projection")
            .fetch_optional(pool)
            .await
            .unwrap();

        // The previous image accepts the unknown migration only while compatible.
        $run(pool, baseline, startup())
            .await
            .expect("the older image can start with the verified minimum");
        // Apply a generation-changing migration to an existing record. A
        // failed migration must roll back the compatibility floor as well.
        let broken_generation_change = with_upgrade(
            &upgrade,
            1000,
            sqlx::SqlStr::from_static("SELECT id FROM azami_nonexistent"),
        );
        assert_eq!(
            $run(pool, &broken_generation_change, None).await,
            Err(MigrationFailure::Apply),
        );
        $run(pool, baseline, startup())
            .await
            .expect("a failed generation change must leave the old image compatible");
        let generation_change = with_upgrade(&upgrade, 1000, sqlx::SqlStr::from_static("SELECT 1"));
        assert_eq!(
            $run(pool, &generation_change, startup()).await,
            Err(MigrationFailure::RequiresMigration),
        );
        $run(pool, &generation_change, None)
            .await
            .expect("an explicit migration must raise the compatibility floor");
        let minimum: i64 =
            sqlx::query_scalar("SELECT minimum_generation FROM azami_ledger_compatibility")
                .fetch_one(pool)
                .await
                .unwrap();
        assert_eq!(minimum, 2);
        assert_eq!(
            $run(pool, baseline, startup()).await,
            Err(MigrationFailure::IncompatibleGeneration),
        );
        assert_eq!(
            $run(pool, &upgrade, None).await,
            Err(MigrationFailure::IncompatibleGeneration),
        );
        sqlx::query("UPDATE azami_ledger_compatibility SET minimum_generation = 1")
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("UPDATE _sqlx_migrations SET checksum = $1 WHERE version = 1")
            .bind(vec![0_u8; 48])
            .execute(pool)
            .await
            .unwrap();
        assert_eq!(
            $run(pool, baseline, startup()).await,
            Err(MigrationFailure::InvalidHistory)
        );

        sqlx::query("DELETE FROM azami_ledger_compatibility")
            .execute(pool)
            .await
            .unwrap();
        assert_eq!(
            $run(pool, &upgrade, None).await,
            Err(MigrationFailure::InvalidMetadata)
        );
    }};
}

pub(super) use ledger_cases;
