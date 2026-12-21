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
            Err(MigrationFailure::StartupTimeout),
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

        assert_eq!(
            $run(pool, baseline, startup()).await,
            Err(MigrationFailure::IncompatibleGeneration)
        );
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
        $run(pool, &upgrade, startup())
            .await
            .expect("a failed generation change leaves the last successful history usable");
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

/// Exercise a replacement against the same ledger and a contended database.
macro_rules! additive_startup_cases {
    ($pool:expr, $migrations:expr, $run:path, $begin:literal, $hold:literal) => {{
        use crate::MigrationFailure;
        use sqlx::migrate::{Migration, MigrationType, Migrator};
        use std::time::Duration;
        use tokio::time::{Instant, timeout};

        let pool = $pool;
        let old = Migrator {
            migrations: $migrations
                .iter()
                .filter(|migration| migration.version == 1)
                .cloned()
                .collect::<Vec<_>>()
                .into(),
            ..Migrator::DEFAULT
        };
        let mut migrations: Vec<_> = old.iter().cloned().collect();
        migrations.push(Migration::new(
            997,
            "expand the fixture".into(),
            MigrationType::Simple,
            sqlx::SqlStr::from_static(
                "CREATE TABLE azami_extra (id BIGINT);
                 ALTER TABLE azami_old ADD COLUMN note TEXT",
            ),
            false,
        ));
        let new = Migrator {
            migrations: migrations.into(),
            ..Migrator::DEFAULT
        };
        let startup = || Some(Instant::now() + Duration::from_secs(10));
        $run(pool, &old, startup()).await.unwrap();
        sqlx::query("CREATE TABLE azami_old (id BIGINT)")
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO azami_old (id) VALUES (42)")
            .execute(pool)
            .await
            .unwrap();

        let history = "SELECT version, checksum, success FROM _sqlx_migrations ORDER BY version";
        let metadata = "SELECT singleton, minimum_generation FROM azami_ledger_compatibility";
        let before_history: Vec<(i64, Vec<u8>, bool)> =
            sqlx::query_as(history).fetch_all(pool).await.unwrap();
        let before_metadata: Vec<(i64, i64)> =
            sqlx::query_as(metadata).fetch_all(pool).await.unwrap();
        assert_eq!(
            $run(
                pool,
                &new,
                Some(Instant::now() + Duration::from_millis(500))
            )
            .await,
            Err(MigrationFailure::StartupBudgetInsufficient)
        );
        assert_eq!(
            sqlx::query_as::<_, (i64, Vec<u8>, bool)>(history)
                .fetch_all(pool)
                .await
                .unwrap(),
            before_history
        );
        assert_eq!(
            sqlx::query_as::<_, (i64, i64)>(metadata)
                .fetch_all(pool)
                .await
                .unwrap(),
            before_metadata
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT id FROM azami_old")
                .fetch_all(pool)
                .await
                .unwrap(),
            [42]
        );
        assert!(
            sqlx::query("SELECT id FROM azami_extra")
                .fetch_optional(pool)
                .await
                .is_err()
        );

        let mut blocker = pool.begin_with($begin).await.unwrap();
        sqlx::query($hold).execute(&mut *blocker).await.unwrap();
        let outcome = timeout(
            Duration::from_secs(3),
            $run(
                pool,
                &new,
                Some(Instant::now() + Duration::from_millis(1500)),
            ),
        )
        .await;
        blocker.rollback().await.unwrap();
        assert_eq!(
            outcome.expect("startup must enforce the database deadline"),
            Err(MigrationFailure::StartupTimeout)
        );
        assert!(
            sqlx::query("SELECT id FROM azami_extra")
                .fetch_optional(pool)
                .await
                .is_err()
        );
        assert!(
            sqlx::query("SELECT note FROM azami_old")
                .fetch_optional(pool)
                .await
                .is_err()
        );
        let versions: Vec<i64> =
            sqlx::query_scalar("SELECT version FROM _sqlx_migrations ORDER BY version")
                .fetch_all(pool)
                .await
                .unwrap();
        assert_eq!(versions, [1]);

        $run(pool, &old, startup())
            .await
            .expect("the old image starts after a failed replacement");
        $run(pool, &new, startup())
            .await
            .expect("the new image starts without explicit migration");
        assert_eq!(
            $run(pool, &old, startup()).await,
            Err(MigrationFailure::IncompatibleGeneration)
        );
        sqlx::query("INSERT INTO azami_old (id) VALUES (43)")
            .execute(pool)
            .await
            .unwrap();
        let rows: Vec<(i64, Option<String>)> =
            sqlx::query_as("SELECT id, note FROM azami_old ORDER BY id")
                .fetch_all(pool)
                .await
                .unwrap();
        assert_eq!(rows, [(42, None), (43, None)]);
        let minimum: i64 =
            sqlx::query_scalar("SELECT minimum_generation FROM azami_ledger_compatibility")
                .fetch_one(pool)
                .await
                .unwrap();
        assert_eq!(minimum, 1);
    }};
}

pub(super) use additive_startup_cases;

// Exercise an incomplete restore with intact migration history in both modes.
macro_rules! missing_event_table_cases {
    ($pool:expr, $migrations:expr, $run:path) => {{
        use crate::MigrationFailure;
        use std::time::Duration;
        use tokio::time::Instant;

        let pool = $pool;
        $run(pool, $migrations, None).await.unwrap();
        let history = "SELECT version, checksum FROM _sqlx_migrations ORDER BY version";
        let before: Vec<(i64, Vec<u8>)> = sqlx::query_as(history).fetch_all(pool).await.unwrap();
        assert!(!before.is_empty());
        sqlx::query("ALTER TABLE azami_ledger_events RENAME TO restored_event_backup")
            .execute(pool)
            .await
            .unwrap();

        let mut outcomes = Vec::new();
        for deadline in [Some(Instant::now() + Duration::from_secs(10)), None] {
            outcomes.push($run(pool, $migrations, deadline).await);
            let after: Vec<(i64, Vec<u8>)> = sqlx::query_as(history).fetch_all(pool).await.unwrap();
            assert_eq!(after, before);
            sqlx::query("SELECT 1 FROM restored_event_backup")
                .fetch_all(pool)
                .await
                .unwrap();
            assert!(
                sqlx::query("SELECT 1 FROM azami_ledger_events")
                    .fetch_all(pool)
                    .await
                    .is_err()
            );
        }
        assert_eq!(outcomes, [Err(MigrationFailure::IncompleteSchema); 2]);
    }};
}

pub(crate) use missing_event_table_cases;

macro_rules! release_suffix_rollback_cases {
    ($pool:expr, $migrations:expr, $run:path) => {{
        use crate::MigrationFailure;
        use sqlx::migrate::{Migrate, Migration, MigrationType, Migrator};

        let pool = $pool;
        let migrations = $migrations;
        let mut entries: Vec<_> = migrations.iter().cloned().collect();
        let last = entries.last_mut().unwrap();
        *last = Migration::new(
            last.version,
            last.description.clone(),
            MigrationType::Simple,
            sqlx::SqlStr::from_static(
                "CREATE TABLE azami_interrupted_release (id INTEGER);
                 SELECT id FROM azami_nonexistent_release",
            ),
            false,
        );
        let broken = Migrator {
            migrations: entries.into(),
            ..Migrator::DEFAULT
        };
        assert_eq!($run(pool, &broken, None).await, Err(MigrationFailure::Apply));
        assert!(
            sqlx::query("SELECT version FROM _sqlx_migrations")
                .fetch_optional(pool)
                .await
                .is_err(),
            "an interrupted empty Ledger must remain empty"
        );

        let mut tx = pool.begin().await.unwrap();
        tx.ensure_migrations_table(&migrations.table_name).await.unwrap();
        for entry in migrations.iter().take(2) {
            tx.apply(&migrations.table_name, entry).await.unwrap();
        }
        sqlx::raw_sql(
            "INSERT INTO azami_ledger_events
                (sequence, event_id, run_id, event_type, schema_version, occurred_at, transition)
             VALUES (1, 'release-report', 'run:fixture', 'report_recorded', 1, 1, '{}');
             INSERT INTO azami_ledger_command_results VALUES ('release-command', 'run:fixture', 1, 1);
             INSERT INTO azami_report_content VALUES (1, 'Report preserved', 'screened', 'report');",
        )
        .execute(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let history = "SELECT version, checksum, success FROM _sqlx_migrations ORDER BY version";
        let before: Vec<(i64, Vec<u8>, bool)> = sqlx::query_as(history).fetch_all(pool).await.unwrap();
        let report = "SELECT e.event_id, c.first_sequence, c.last_sequence, r.body
            FROM azami_ledger_events e
            JOIN azami_report_content r ON r.event_sequence = e.sequence
            JOIN azami_ledger_command_results c ON c.run_id = e.run_id";
        let check_preserved = || async {
            let rows: Vec<(String, i64, i64, String)> =
                sqlx::query_as(report).fetch_all(pool).await.unwrap();
            assert_eq!(rows, [("release-report".into(), 1, 1, "Report preserved".into())]);
        };

        assert_eq!($run(pool, &broken, None).await, Err(MigrationFailure::Apply));
        let after: Vec<(i64, Vec<u8>, bool)> = sqlx::query_as(history).fetch_all(pool).await.unwrap();
        assert_eq!(after, before);
        check_preserved().await;
        for sql in ["SELECT 1 FROM azami_direct_deliveries", "SELECT 1 FROM azami_interrupted_release"] {
            assert!(sqlx::query(sql).fetch_optional(pool).await.is_err());
        }

        $run(pool, migrations, None).await.unwrap();
        $run(pool, migrations, None).await.unwrap();
        let after: Vec<(i64, Vec<u8>, bool)> = sqlx::query_as(history).fetch_all(pool).await.unwrap();
        let expected: Vec<_> = migrations
            .iter()
            .map(|entry| (entry.version, entry.checksum.to_vec(), true))
            .collect();
        assert_eq!(after, expected);
        check_preserved().await;
    }};
}

pub(crate) use release_suffix_rollback_cases;
