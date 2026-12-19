use super::*;
use crate::{MigrationMode, Storage, StorageError};
use sha2::{Digest, Sha256};
use std::time::Duration;

const STARTUP: MigrationMode = MigrationMode::Startup {
    budget: Duration::from_secs(10),
};

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_guard_refuses_unknown_and_old_ledgers_without_writes() {
    let base = test_postgres_url("AZAMI_TEST_POSTGRES_URL").unwrap();
    let control = connect(&base).await.unwrap();
    sqlx::query("CREATE SCHEMA azami_guard_fixture")
        .execute(&control)
        .await
        .unwrap();
    let url = schema_url(&base, "azami_guard_fixture");
    let pool = connect(&url).await.unwrap();
    sqlx::raw_sql("CREATE TABLE unrelated (id INTEGER); INSERT INTO unrelated VALUES (42)")
        .execute(&pool)
        .await
        .unwrap();

    for mode in [STARTUP, MigrationMode::Explicit] {
        assert!(matches!(
            Storage::open_ledger(&url, mode).await,
            Err(StorageError::Migrate(
                _,
                MigrationFailure::UnrecognizedLedger
            ))
        ));
        assert_eq!(
            sqlx::query_as::<_, (i32, bool)>(
                "SELECT id, to_regclass('_sqlx_migrations') IS NULL FROM unrelated"
            )
            .fetch_one(&pool)
            .await
            .unwrap(),
            (42, true)
        );
    }
    sqlx::query("DROP TABLE unrelated")
        .execute(&pool)
        .await
        .unwrap();
    MIGRATIONS.run(&pool).await.unwrap();
    let body = "The previous Ledger retained this Result.";
    let payload = serde_json::json!({
        "facts": {
            "record_report": {
                "assignment": "task:before-baseline",
                "report": {"id": "report:before-baseline", "kind": "result", "by": "member"}
            }
        },
        "body_sha256": hex::encode(Sha256::digest(body.as_bytes())),
    });
    let inserted = sqlx::query(
        "WITH event AS (
             INSERT INTO azami_ledger_events
                 (event_id, run_id, assignment_id, event_type, schema_version,
                  occurred_at, actor_member_id, command_id, transition)
             VALUES ('report:before-baseline', 'run:before-baseline', 'task:before-baseline',
                     'assignment_reported', 2, 1, 'member', 'before-baseline', $1)
             RETURNING sequence, run_id, command_id
         ), recorded AS (
             INSERT INTO azami_ledger_command_results
                 (command_id, run_id, first_sequence, last_sequence)
             SELECT command_id, run_id, sequence, sequence FROM event
             RETURNING first_sequence
         )
         INSERT INTO azami_report_content (event_sequence, body, redaction_state, retention_class)
         SELECT first_sequence, $2, 'screened', 'report' FROM recorded",
    )
    .bind(payload.to_string())
    .bind(body)
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(inserted.rows_affected(), 1);
    let snapshot = || {
        sqlx::query_scalar::<_, String>(
            "SELECT jsonb_build_object(
                'migrations', (SELECT jsonb_agg(m ORDER BY version) FROM _sqlx_migrations AS m),
                'events', (SELECT jsonb_agg(e ORDER BY sequence) FROM azami_ledger_events AS e),
                'commands', (SELECT jsonb_agg(c ORDER BY command_id) FROM azami_ledger_command_results AS c),
                'reports', (SELECT jsonb_agg(r ORDER BY event_sequence) FROM azami_report_content AS r)
            )::text",
        )
        .fetch_one(&pool)
    };
    let retained = snapshot().await.unwrap();
    for mode in [STARTUP, MigrationMode::Explicit] {
        assert!(matches!(
            Storage::open_ledger(&url, mode).await,
            Err(StorageError::Migrate(
                _,
                MigrationFailure::IncompatibleGeneration
            ))
        ));
        assert_eq!(snapshot().await.unwrap(), retained, "{mode:?}");
    }
    pool.close().await;
    sqlx::query("DROP SCHEMA azami_guard_fixture CASCADE")
        .execute(&control)
        .await
        .unwrap();
}

fn schema_url(base: &str, schema: &str) -> String {
    let mut url = url::Url::parse(base).unwrap();
    url.query_pairs_mut()
        .append_pair("options", &format!("-csearch_path={schema}"));
    url.into()
}

async fn history(pool: &PgPool) -> Vec<(i64, Vec<u8>, String)> {
    sqlx::query_as(
        "SELECT version, checksum, installed_on::text FROM _sqlx_migrations ORDER BY version",
    )
    .fetch_all(pool)
    .await
    .unwrap()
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
    assert_eq!(count, 2);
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

async fn catalog(pool: &PgPool) -> Vec<String> {
    sqlx::query_scalar(include_str!("baseline_catalog.sql"))
        .fetch_all(pool)
        .await
        .unwrap()
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_baseline_matches_the_previous_schema_and_seeds() {
    let base = test_postgres_url("AZAMI_TEST_POSTGRES_URL").unwrap();
    let control = connect(&base).await.unwrap();
    sqlx::raw_sql("CREATE SCHEMA baseline_compare_old; CREATE SCHEMA baseline_compare_new")
        .execute(&control)
        .await
        .unwrap();
    let old = connect(&schema_url(&base, "baseline_compare_old"))
        .await
        .unwrap();
    let new_url = schema_url(&base, "baseline_compare_new");
    let new = connect(&new_url).await.unwrap();
    MIGRATIONS.run(&old).await.unwrap();
    // Remove only the approved authentication differences from the comparison.
    // The separate admission test still checks the unmodified historical Ledger.
    sqlx::raw_sql(
        "ALTER TABLE azami_worker_registrations DROP COLUMN pairing_digest,
             DROP COLUMN pairing_expires_at_ms;
         ALTER TABLE azami_enrollment_control DROP COLUMN static_worker;",
    )
    .execute(&old)
    .await
    .unwrap();
    // Model an unconfirmed outcome where the first attempt left an empty destination.
    compatibility::reconcile_commit(
        Err(MigrationFailure::CommitUnconfirmed),
        migrate_with(&new, &BASELINE_MIGRATIONS, None),
    )
    .await
    .unwrap();

    fn normalized(entries: Vec<String>) -> Vec<serde_json::Value> {
        entries
            .iter()
            .map(|entry| {
                let mut entry: serde_json::Value = serde_json::from_str(entry).unwrap();
                if entry[0] == "trigger" {
                    // The new trigger body qualifies its relation through the
                    // trigger's schema. Compare its binding and test projection
                    // behavior separately rather than preserving old SQL text.
                    entry[8] = serde_json::Value::Null;
                    // Only the baseline pins the trigger function's search path.
                    entry[10] = serde_json::Value::Null;
                }
                entry
            })
            .collect()
    }
    assert_eq!(
        normalized(catalog(&old).await),
        normalized(catalog(&new).await)
    );
    for seed in [
        "SELECT singleton::bigint FROM azami_enrollment_control",
        "SELECT bytes FROM azami_message_body_usage WHERE team = '' AND member = ''",
    ] {
        let before: i64 = sqlx::query_scalar(seed).fetch_one(&old).await.unwrap();
        let after: i64 = sqlx::query_scalar(seed).fetch_one(&new).await.unwrap();
        assert_eq!(before, after);
    }
    let committed = history(&new).await;
    // Reclassify an already committed destination without simulating a transport failure.
    compatibility::reconcile_commit(
        Err(MigrationFailure::CommitUnconfirmed),
        migrate_with(
            &new,
            &BASELINE_MIGRATIONS,
            Some(Instant::now() + Duration::from_secs(10)),
        ),
    )
    .await
    .unwrap();
    assert_eq!(history(&new).await, committed);
    Storage::open_ledger(&new_url, STARTUP).await.unwrap();
    sqlx::raw_sql(
        "DROP SCHEMA baseline_compare_old CASCADE; DROP SCHEMA baseline_compare_new CASCADE",
    )
    .execute(&control)
    .await
    .unwrap();
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_baseline_refuses_damaged_objects_and_seeds_without_writes() {
    let base = test_postgres_url("AZAMI_TEST_POSTGRES_URL").unwrap();
    let control = connect(&base).await.unwrap();
    let url = schema_url(&base, "baseline_damage");
    for (statement, failure) in [
        (
            "DROP TABLE azami_report_content",
            MigrationFailure::IncompleteSchema,
        ),
        (
            "ALTER TABLE azami_ledger_events DISABLE TRIGGER azami_team_name_changed",
            MigrationFailure::IncompleteSchema,
        ),
        (
            "ALTER FUNCTION azami_project_team_name() RESET search_path;
             CREATE FUNCTION azami_project_team_name(integer) RETURNS integer LANGUAGE SQL
             SET search_path TO pg_catalog, pg_temp AS 'SELECT $1'",
            MigrationFailure::IncompleteSchema,
        ),
        (
            "DELETE FROM azami_enrollment_control",
            MigrationFailure::IncompleteSchema,
        ),
        (
            "DELETE FROM azami_message_body_usage",
            MigrationFailure::IncompleteSchema,
        ),
        (
            "UPDATE _sqlx_migrations SET checksum = decode(repeat('00', 48), 'hex')",
            MigrationFailure::InvalidHistory,
        ),
        (
            "DELETE FROM _sqlx_migrations",
            MigrationFailure::InvalidHistory,
        ),
    ] {
        sqlx::query("CREATE SCHEMA baseline_damage")
            .execute(&control)
            .await
            .unwrap();
        let pool = connect(&url).await.unwrap();
        migrate(&pool, None).await.unwrap();
        sqlx::raw_sql(statement).execute(&pool).await.unwrap();
        let snapshot = async || {
            let values: (i64, i64, i64) = sqlx::query_as(
                "SELECT (SELECT count(*) FROM azami_enrollment_control),
                        (SELECT count(*) FROM azami_message_body_usage),
                        (SELECT last_value FROM azami_ledger_events_sequence_seq)",
            )
            .fetch_one(&pool)
            .await
            .unwrap();
            (catalog(&pool).await, history(&pool).await, values)
        };
        let before = snapshot().await;
        for mode in [STARTUP, MigrationMode::Explicit] {
            assert_eq!(
                Storage::open_ledger(&url, mode).await.err(),
                Some(StorageError::Migrate(crate::Backend::Postgres, failure)),
                "{statement}"
            );
            assert_eq!(snapshot().await, before);
        }
        pool.close().await;
        sqlx::query("DROP SCHEMA baseline_damage CASCADE")
            .execute(&control)
            .await
            .unwrap();
    }
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_baseline_pins_target_and_ignores_shadows() {
    let base = test_postgres_url("AZAMI_TEST_POSTGRES_URL").unwrap();
    let control = connect(&base).await.unwrap();
    sqlx::raw_sql("CREATE SCHEMA baseline_target; CREATE SCHEMA baseline_shadow")
        .execute(&control)
        .await
        .unwrap();
    let other = connect(&schema_url(&base, "baseline_shadow"))
        .await
        .unwrap();
    migrate(&other, None).await.unwrap();
    let other_before = (catalog(&other).await, history(&other).await);
    let missing = schema_url(&base, "baseline_missing,baseline_shadow");
    for mode in [STARTUP, MigrationMode::Explicit] {
        assert_eq!(
            Storage::open_ledger(&missing, mode).await.err(),
            Some(StorageError::Connect(
                crate::Backend::Postgres,
                ConnectionFailure::InvalidSchema
            ))
        );
    }
    let url = schema_url(&base, "baseline_target,baseline_shadow");
    let options: PgConnectOptions = url.parse().unwrap();
    let expected_database = options
        .get_database()
        .unwrap_or_else(|| options.get_username());
    let mut unverified = options.connect().await.unwrap();
    let other_database = format!("{expected_database}-different");
    assert_eq!(
        LedgerTarget::resolve(&mut unverified, &other_database)
            .await
            .err(),
        Some(ConnectionFailure::InvalidSchema)
    );
    let original_target = LedgerTarget::resolve(&mut unverified, expected_database)
        .await
        .unwrap();
    let wrong_database = LedgerTarget {
        database: other_database,
        ..original_target.clone()
    };
    let error = wrong_database.bind(&mut unverified).await.unwrap_err();
    assert_eq!(
        connection_failure(error, &options),
        ConnectionFailure::InvalidSchema
    );
    let pool = connect(&url).await.unwrap();
    migrate(&pool, None).await.unwrap();
    let mut held = pool.acquire().await.unwrap();
    sqlx::raw_sql("CREATE TEMP TABLE _sqlx_migrations (version bigint); INSERT INTO pg_temp._sqlx_migrations VALUES (0)")
        .execute(&mut *held).await.unwrap();
    let mut independent = pool.acquire().await.unwrap();
    let selected: String = sqlx::query_scalar("SELECT current_schema()::text")
        .fetch_one(&mut *independent)
        .await
        .unwrap();
    assert_eq!(selected, "baseline_target");
    let versions: Vec<i64> =
        sqlx::query_scalar("SELECT version FROM _sqlx_migrations ORDER BY version")
            .fetch_all(&mut *independent)
            .await
            .unwrap();
    assert_eq!(versions, [16, 17]);
    drop(independent);
    let mut checked = held.begin().await.unwrap();
    validate_and_apply(&mut checked, &BASELINE_MIGRATIONS, None)
        .await
        .unwrap();
    checked.rollback().await.unwrap();

    sqlx::query("DROP TABLE baseline_target._sqlx_migrations")
        .execute(&mut *held)
        .await
        .unwrap();
    let mut checked = held.begin().await.unwrap();
    assert_eq!(
        validate_and_apply(&mut checked, &BASELINE_MIGRATIONS, None).await,
        Err(MigrationFailure::UnrecognizedLedger)
    );
    checked.rollback().await.unwrap();
    let fake: i64 = sqlx::query_scalar("SELECT version FROM pg_temp._sqlx_migrations")
        .fetch_one(&mut *held)
        .await
        .unwrap();
    assert_eq!(fake, 0);
    assert_eq!((catalog(&other).await, history(&other).await), other_before);
    drop(held);
    pool.close().await;
    sqlx::raw_sql("DROP SCHEMA baseline_target CASCADE; CREATE SCHEMA baseline_target")
        .execute(&control)
        .await
        .unwrap();
    assert!(matches!(
        original_target.bind(&mut unverified).await,
        Err(sqlx::Error::Configuration(_))
    ));
    assert_eq!((catalog(&other).await, history(&other).await), other_before);
    sqlx::raw_sql("DROP SCHEMA baseline_target; DROP SCHEMA baseline_shadow CASCADE")
        .execute(&control)
        .await
        .unwrap();
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_baseline_default_path_refuses_old_role_schema_without_touching_public() {
    let base = test_postgres_url("AZAMI_TEST_POSTGRES_URL").unwrap();
    let control = connect(&base).await.unwrap();
    sqlx::query("CREATE DATABASE azami_baseline_role_fixture")
        .execute(&control)
        .await
        .unwrap();
    let mut url = url::Url::parse(&base).unwrap();
    url.set_path("/azami_baseline_role_fixture");
    let public = connect(&schema_url(url.as_str(), "public")).await.unwrap();
    let role: String = sqlx::query_scalar("SELECT current_user::text")
        .fetch_one(&public)
        .await
        .unwrap();
    let create: String =
        sqlx::query_scalar("SELECT pg_catalog.format('CREATE SCHEMA %I', $1::text)")
            .bind(&role)
            .fetch_one(&public)
            .await
            .unwrap();
    sqlx::query(sqlx::AssertSqlSafe(create))
        .execute(&public)
        .await
        .unwrap();

    let old = connect(url.as_str()).await.unwrap();
    MIGRATIONS.run(&old).await.unwrap();
    let old_before = (catalog(&old).await, history(&old).await);
    assert!(catalog(&public).await.is_empty());
    for mode in [STARTUP, MigrationMode::Explicit] {
        assert_eq!(
            Storage::open_ledger(url.as_str(), mode).await.err(),
            Some(StorageError::Migrate(
                crate::Backend::Postgres,
                MigrationFailure::IncompatibleGeneration
            ))
        );
        assert_eq!((catalog(&old).await, history(&old).await), old_before);
        assert!(catalog(&public).await.is_empty());
        let history_exists: bool =
            sqlx::query_scalar("SELECT to_regclass('public._sqlx_migrations') IS NOT NULL")
                .fetch_one(&public)
                .await
                .unwrap();
        assert!(!history_exists);
    }
    old.close().await;
    public.close().await;
    sqlx::query("DROP DATABASE azami_baseline_role_fixture")
        .execute(&control)
        .await
        .unwrap();
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_baseline_waits_for_lock_and_rolls_back_after_ddl_timeout() {
    let base = test_postgres_url("AZAMI_TEST_POSTGRES_URL").unwrap();
    let admin = connect(&base).await.unwrap();
    sqlx::query("CREATE DATABASE azami_baseline_deadline")
        .execute(&admin)
        .await
        .unwrap();
    let mut address = url::Url::parse(&base).unwrap();
    address.set_path("/azami_baseline_deadline");
    let pool = connect(address.as_str()).await.unwrap();

    let mut lock = pool.acquire().await.unwrap();
    lock.lock().await.unwrap();
    assert_eq!(
        migrate(&pool, Some(Instant::now() + Duration::from_millis(100))).await,
        Err(MigrationFailure::StartupTimeout)
    );
    assert!(catalog(&pool).await.is_empty());
    let open = migrate(&pool, Some(Instant::now() + Duration::from_secs(10)));
    tokio::pin!(open);
    tokio::select! {
        result = &mut open => panic!("migration returned while the SQLx lock was held: {result:?}"),
        () = tokio::time::sleep(Duration::from_millis(100)) => {}
    }
    lock.unlock().await.unwrap();
    drop(lock);
    open.await.unwrap();

    sqlx::raw_sql(
        "CREATE SCHEMA baseline_timeout;
         CREATE FUNCTION public.pause_baseline_ddl() RETURNS event_trigger LANGUAGE plpgsql AS $$
         BEGIN
             IF current_schema() = 'baseline_timeout' THEN
                 PERFORM pg_advisory_xact_lock(1234, 789);
             END IF;
         END $$;
         CREATE EVENT TRIGGER pause_baseline_ddl ON ddl_command_end
         EXECUTE FUNCTION public.pause_baseline_ddl()",
    )
    .execute(&pool)
    .await
    .unwrap();
    let mut blocker = pool.acquire().await.unwrap();
    sqlx::query("SELECT pg_advisory_lock(1234, 789)")
        .execute(&mut *blocker)
        .await
        .unwrap();

    let blocked = schema_url(address.as_str(), "baseline_timeout");
    let candidate = connect(&blocked).await.unwrap();
    let deadline = Instant::now() + Duration::from_secs(9);
    let migrate = super::migrate(&candidate, Some(deadline));
    tokio::pin!(migrate);
    let ddl_started = async {
        loop {
            let blocked: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM pg_catalog.pg_locks
                 WHERE locktype = 'advisory' AND classid = 1234 AND objid = 789 AND NOT granted)",
            )
            .fetch_one(&pool)
            .await
            .unwrap();
            if blocked {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    tokio::select! {
        result = &mut migrate => panic!("migration returned before waiting inside DDL: {result:?}"),
        () = ddl_started => {}
    }
    assert_eq!(migrate.await, Err(MigrationFailure::StartupTimeout));
    assert!(catalog(&candidate).await.is_empty());
    let has_history: bool =
        sqlx::query_scalar("SELECT to_regclass('baseline_timeout._sqlx_migrations') IS NOT NULL")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(!has_history);
    sqlx::query("SELECT pg_advisory_unlock(1234, 789)")
        .execute(&mut *blocker)
        .await
        .unwrap();
    drop(blocker);
    candidate.close().await;
    pool.close().await;
    sqlx::query("DROP DATABASE azami_baseline_deadline")
        .execute(&admin)
        .await
        .unwrap();
}
