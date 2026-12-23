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
