use crate::{Backend, ConnectionFailure, MigrationFailure, StorageError, compatibility};
use sqlx::migrate::{Migrate, Migrator};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions, PgSslMode};
use sqlx::{ConnectOptions, Connection, PgConnection, PgPool};
use std::net::IpAddr;
use tokio::time::Instant;

/// A PostgreSQL test URL was rejected before a database connection was opened.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum PostgresTestTargetError {
    #[error("set AZAMI_TEST_POSTGRES_DISPOSABLE=1 for a disposable test database")]
    DisposableMarkerRequired,
    #[error("set {0} to a disposable PostgreSQL test database URL")]
    MissingUrl(&'static str),
    #[error("the test database URL must use postgres:// or postgresql://")]
    InvalidScheme,
    #[error("the PostgreSQL test database URL is invalid")]
    InvalidUrl,
    #[error("the PostgreSQL test URL must explicitly name a host, address, or Unix socket")]
    MissingEndpoint,
    #[error(
        "remote PostgreSQL tests require sslmode=require, verify-ca, or verify-full in the URL"
    )]
    TlsRequired,
}

/// Load and validate the URL for a disposable PostgreSQL test database.
///
/// This helper is for test entry points and performs no network I/O.
///
/// # Errors
///
/// Rejects a missing disposable marker, an invalid target, or a remote URL
/// that does not require TLS. Error messages omit the URL and credentials.
pub fn test_postgres_url(variable: &'static str) -> Result<String, PostgresTestTargetError> {
    let marker = std::env::var("AZAMI_TEST_POSTGRES_DISPOSABLE").ok();
    require_disposable_marker(marker.as_deref())?;
    let url = std::env::var(variable).map_err(|_| PostgresTestTargetError::MissingUrl(variable))?;
    let hostaddr = std::env::var("PGHOSTADDR").ok();
    validate_postgres_test_url(&url, marker.as_deref(), hostaddr.as_deref())?;
    Ok(url)
}

fn require_disposable_marker(marker: Option<&str>) -> Result<(), PostgresTestTargetError> {
    if marker == Some("1") {
        Ok(())
    } else {
        Err(PostgresTestTargetError::DisposableMarkerRequired)
    }
}

fn validate_postgres_test_url(
    raw: &str,
    disposable: Option<&str>,
    inherited_hostaddr: Option<&str>,
) -> Result<(), PostgresTestTargetError> {
    use PostgresTestTargetError::{InvalidScheme, InvalidUrl, MissingEndpoint, TlsRequired};

    require_disposable_marker(disposable)?;
    if !matches!(raw.split_once("://"), Some(("postgres" | "postgresql", _))) {
        return Err(InvalidScheme);
    }
    let url = url::Url::parse(raw).map_err(|_| InvalidUrl)?;
    let options = PgConnectOptions::from_url(&url).map_err(|_| InvalidUrl)?;

    // Follow SQLx's transport ordering. An explicit socket takes priority over
    // TCP, and the last hostaddr parameter overrides the inherited PGHOSTADDR.
    if options.get_socket().is_some() {
        return Ok(());
    }
    let mut hostaddr = inherited_hostaddr.and_then(|address| address.parse::<IpAddr>().ok());
    let mut explicit_host = url.has_host();
    let mut explicit_hostaddr = false;
    let mut explicit_tls_mode = false;
    for (key, value) in url.query_pairs() {
        match key.as_ref() {
            "host" => explicit_host = !value.is_empty(),
            "hostaddr" => {
                hostaddr = Some(value.parse().map_err(|_| InvalidUrl)?);
                explicit_hostaddr = true;
            }
            "sslmode" | "ssl-mode" => explicit_tls_mode = true,
            _ => {}
        }
    }
    if !explicit_host && !explicit_hostaddr {
        return Err(MissingEndpoint);
    }
    let address = hostaddr.or_else(|| {
        options
            .get_host()
            .trim_start_matches('[')
            .trim_end_matches(']')
            .parse()
            .ok()
    });
    if address.is_some_and(|address| address.is_loopback())
        || (explicit_tls_mode
            && matches!(
                options.get_ssl_mode(),
                PgSslMode::Require | PgSslMode::VerifyCa | PgSslMode::VerifyFull
            ))
    {
        Ok(())
    } else {
        Err(TlsRequired)
    }
}

#[cfg(test)]
mod target_tests {
    use super::{test_postgres_url, validate_postgres_test_url};

    #[test]
    #[ignore = "preflight for cargo xtask check --postgres"]
    fn check_postgres_test_targets() -> Result<(), String> {
        const REQUIRED: &str = "AZAMI_TEST_POSTGRES_URL";
        const OPTIONAL: &[&str] = &[
            "AZAMI_TEST_POSTGRES_REPORT_LEDGER_URL",
            "AZAMI_TEST_POSTGRES_REPORT_E2E_URL",
            "AZAMI_TEST_POSTGRES_STAGE_B_URL",
        ];
        let optional = OPTIONAL
            .iter()
            .copied()
            .filter(|variable| std::env::var_os(variable).is_some());
        for variable in std::iter::once(REQUIRED).chain(optional) {
            test_postgres_url(variable)
                .map_err(|error| format!("PostgreSQL test target {variable}: {error}"))?;
        }
        Ok(())
    }

    #[test]
    fn rejects_unsafe_database_targets() {
        for (url, marker, hostaddr) in [
            ("postgres://127.0.0.1/db", None, None),
            ("postgres://127.0.0.1/db", Some("true"), None),
            ("sqlite://:memory:", Some("1"), None),
            ("postgres:example.test", Some("1"), None),
            ("postgres:///", Some("1"), None),
            ("postgres://db.example.test/db", Some("1"), None),
            (
                "postgres://db.example.test/db?sslmode=prefer",
                Some("1"),
                None,
            ),
            (
                "postgres://db.example.test/db?sslmode=allow",
                Some("1"),
                None,
            ),
            (
                "postgres://db.example.test/db?sslmode=disable",
                Some("1"),
                None,
            ),
            (
                "postgres://db.example.test/db?sslmode=bogus",
                Some("1"),
                None,
            ),
            (
                "postgres://db.example.test/db?sslmode=require&ssl-mode=disable",
                Some("1"),
                None,
            ),
            (
                "postgres://127.0.0.1/db?host=db.example.test",
                Some("1"),
                None,
            ),
            (
                "postgres://127.0.0.1/db?hostaddr=192.0.2.2",
                Some("1"),
                None,
            ),
            ("postgres://127.0.0.1/db", Some("1"), Some("192.0.2.2")),
        ] {
            assert!(
                validate_postgres_test_url(url, marker, hostaddr).is_err(),
                "{url}"
            );
        }
    }

    #[test]
    fn accepts_disposable_local_and_tls_targets() {
        for (url, hostaddr) in [
            ("postgres://127.0.0.1/db", None),
            ("postgresql://[::1]/db", None),
            (
                "postgres://localhost/db?host=%2Ftmp%2Fazami-example",
                Some("192.0.2.2"),
            ),
            ("postgresql://db.example.test/db?sslmode=require", None),
            ("postgresql://db.example.test/db?sslmode=verify-ca", None),
            ("postgresql://db.example.test/db?sslmode=verify-full", None),
            (
                "postgresql://db.example.test/db?hostaddr=127.0.0.1",
                Some("192.0.2.2"),
            ),
        ] {
            assert!(
                validate_postgres_test_url(url, Some("1"), hostaddr).is_ok(),
                "{url}"
            );
        }
    }
}

static MIGRATIONS: Migrator = sqlx::migrate!("./migrations/postgres");
const LEDGER_MARKER: &str = "Azami Ledger format 1";
type Schema = (String, i64);

#[cfg(test)]
mod admission_tests;

async fn selected_schema(connection: &mut PgConnection) -> Result<Schema, sqlx::Error> {
    sqlx::query_as(
        "SELECT nspname::text, oid::bigint FROM pg_catalog.pg_namespace
         WHERE nspname = pg_catalog.current_schema() AND nspname <> 'information_schema'
           AND NOT pg_catalog.starts_with(nspname::text, 'pg_')",
    )
    .fetch_one(connection)
    .await
}

#[expect(
    clippy::disallowed_methods,
    reason = "The PostgreSQL adapter owns its pool."
)]
pub(super) async fn open_ledger(
    url: &str,
    deadline: Option<Instant>,
) -> Result<PgPool, StorageError> {
    let migration = |failure| StorageError::Migrate(Backend::Postgres, failure);
    let options: PgConnectOptions = url.parse().map_err(|_| {
        StorageError::Connect(Backend::Postgres, ConnectionFailure::InvalidConfiguration)
    })?;
    let inspection = async {
        let mut connection = options.connect().await.map_err(|error| {
            StorageError::Connect(Backend::Postgres, connection_failure(error, &options))
        })?;
        let schema = selected_schema(&mut connection)
            .await
            .map_err(|_| migration(MigrationFailure::UnrecognizedLedger))?;
        let shadowed: bool = sqlx::query_scalar(
            "SELECT EXISTS (
                SELECT 1 FROM pg_catalog.pg_class c
                JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace
                WHERE n.nspname = ANY(pg_catalog.current_schemas(false)) AND n.oid::bigint <> $1
                  AND pg_catalog.starts_with(c.relname::text, 'azami_')
             ) AND NOT EXISTS (
                SELECT 1 FROM pg_catalog.pg_class WHERE relnamespace::bigint = $1
                  AND relname = 'azami_ledger_events'
             )",
        )
        .bind(schema.1)
        .fetch_one(&mut connection)
        .await
        .map_err(|_| migration(MigrationFailure::UnrecognizedLedger))?;
        if shadowed {
            return Err(migration(MigrationFailure::UnrecognizedLedger));
        }
        Ok(schema)
    };
    let schema = tokio::time::timeout_at(
        deadline.unwrap_or_else(|| Instant::now() + std::time::Duration::from_secs(30)),
        inspection,
    )
    .await
    .map_err(|_| migration(MigrationFailure::StartupTimeout))??;
    let pinned = schema.clone();
    let pool = PgPoolOptions::new().after_connect(move |connection, _| {
        let pinned = pinned.clone();
        Box::pin(async move {
            sqlx::query("SELECT pg_catalog.set_config('search_path', pg_catalog.quote_ident($1) || ', pg_temp', false)")
                .bind(&pinned.0).execute(&mut *connection).await?;
            if selected_schema(connection).await? != pinned {
                return Err(sqlx::Error::protocol(MigrationFailure::LedgerTargetChanged));
            }
            Ok(())
        })
    }).connect_lazy_with(options);
    migrate_admitted(&pool, &MIGRATIONS, deadline, Some(&schema))
        .await
        .map_err(migration)?;
    Ok(pool)
}

async fn verify_admission(
    connection: &mut PgConnection,
    schema: &Schema,
) -> Result<bool, MigrationFailure> {
    let failed = |_| MigrationFailure::UnrecognizedLedger;
    if selected_schema(connection).await.map_err(failed)? != *schema {
        return Err(MigrationFailure::LedgerTargetChanged);
    }
    let (marker, empty): (Option<String>, bool) = sqlx::query_as(
        "SELECT pg_catalog.obj_description(pg_catalog.to_regclass('_sqlx_migrations'), 'pg_class'),
                NOT EXISTS (SELECT 1 FROM pg_catalog.pg_depend
                  WHERE refclassid = 'pg_catalog.pg_namespace'::pg_catalog.regclass
                    AND refobjid::bigint = $1)",
    )
    .bind(schema.1)
    .fetch_one(connection)
    .await
    .map_err(failed)?;
    match (marker.as_deref(), empty) {
        (Some(LEDGER_MARKER), _) => Ok(false),
        (None, true) => Ok(true),
        _ => Err(MigrationFailure::UnrecognizedLedger),
    }
}

#[expect(
    clippy::disallowed_methods,
    reason = "The PostgreSQL adapter owns its pool."
)]
pub(super) async fn connect(url: &str) -> Result<PgPool, ConnectionFailure> {
    let options: PgConnectOptions = url
        .parse()
        .map_err(|_| ConnectionFailure::InvalidConfiguration)?;
    // The pool retries connection refusals until its deadline and masks the
    // I/O cause. Use a single handshake to validate this deployment's settings.
    let classify = |error| connection_failure(error, &options);
    let connection = options.connect().await.map_err(classify)?;
    connection.close().await.map_err(classify)?;
    PgPoolOptions::new()
        .connect_with(options.clone())
        .await
        .map_err(classify)
}

fn connection_failure(error: sqlx::Error, options: &PgConnectOptions) -> ConnectionFailure {
    use ConnectionFailure as Cause;
    match error {
        sqlx::Error::Configuration(_) => Cause::InvalidConfiguration,
        sqlx::Error::Tls(_) => Cause::TlsFailed,
        sqlx::Error::PoolTimedOut => Cause::Timeout,
        sqlx::Error::Database(error) => match error.code().as_deref() {
            Some("3D000") => Cause::DatabaseMissing,
            Some("42501") => Cause::PermissionDenied,
            Some("53300" | "57P03") => Cause::Busy,
            Some(code) if code.starts_with("28") => Cause::AuthenticationRejected,
            Some("08001" | "08006" | "57P01" | "57P02") => Cause::NetworkUnreachable,
            _ => Cause::Unknown,
        },
        sqlx::Error::Io(error) => postgres_io_failure(&error, options),
        _ => Cause::Unknown,
    }
}

fn postgres_io_failure(error: &std::io::Error, options: &PgConnectOptions) -> ConnectionFailure {
    use ConnectionFailure as Cause;
    use std::io::ErrorKind;
    let uses_tls = !matches!(options.get_ssl_mode(), PgSslMode::Disable);
    let uses_socket = options.get_socket().is_some() || options.get_host().starts_with('/');
    match error.kind() {
        // SQLx may pass rustls handshake I/O errors through without an
        // Error::Tls wrapper. Rustls reports verification failures as InvalidData.
        ErrorKind::InvalidData if uses_tls => Cause::TlsFailed,
        ErrorKind::NotFound if uses_socket => Cause::NetworkUnreachable,
        ErrorKind::NotFound if uses_tls => Cause::TlsFailed,
        ErrorKind::TimedOut => Cause::Timeout,
        ErrorKind::PermissionDenied => Cause::PermissionDenied,
        ErrorKind::AddrNotAvailable
        | ErrorKind::ConnectionRefused
        | ErrorKind::ConnectionReset
        | ErrorKind::ConnectionAborted
        | ErrorKind::HostUnreachable
        | ErrorKind::NetworkUnreachable
        | ErrorKind::NetworkDown
        | ErrorKind::NotConnected => Cause::NetworkUnreachable,
        _ => {
            // Rust's resolver exposes getaddrinfo failures as an unclassified
            // I/O error. Match its fixed prefix and discard the diagnostic.
            let diagnostic = error.to_string();
            if diagnostic.starts_with("failed to lookup address information:")
                || diagnostic == "could not resolve to any addresses"
            {
                Cause::NameResolution
            } else {
                Cause::Unknown
            }
        }
    }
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
    migrate_admitted(pool, migrations, deadline, None).await
}

async fn migrate_admitted(
    pool: &PgPool,
    migrations: &Migrator,
    deadline: Option<Instant>,
    schema: Option<&Schema>,
) -> Result<(), MigrationFailure> {
    let failed = |error| compatibility::database_failure(deadline, &error, MigrationFailure::Apply);
    let mut connection =
        compatibility::within_startup(deadline, async { pool.acquire().await.map_err(failed) })
            .await?;
    // SQLx's session lock also serializes with pre-contract binaries. Never
    // put a connection with session settings or a session lock back in the pool.
    connection.close_on_drop();
    compatibility::within_startup(deadline, async {
        set_migration_timeouts(&mut connection, deadline, false).await?;
        connection.lock().await.map_err(|error| match error {
            sqlx::migrate::MigrateError::Execute(error) => failed(error),
            _ => MigrationFailure::Apply,
        })
    })
    .await?;
    let mut transaction =
        compatibility::within_startup(deadline, async { connection.begin().await.map_err(failed) })
            .await?;
    let result = compatibility::within_startup(deadline, async {
        set_migration_timeouts(&mut transaction, deadline, true).await?;
        // Match the runtime writer lock while changing the ledger schema.
        lock_ledger_writer(&mut transaction).await.map_err(failed)?;
        let fresh = match schema {
            Some(schema) => verify_admission(&mut transaction, schema).await?,
            None => false,
        };
        validate_and_apply(&mut transaction, migrations, deadline).await?;
        if fresh {
            sqlx::query("COMMENT ON TABLE _sqlx_migrations IS 'Azami Ledger format 1'")
                .execute(&mut *transaction)
                .await
                .map_err(failed)?;
        }
        set_migration_timeouts(&mut transaction, deadline, true).await
    })
    .await;
    if let Err(failure) = result {
        transaction.rollback().await.map_err(failed)?;
        return Err(failure);
    }
    transaction.commit().await.map_err(failed)?;
    connection
        .unlock()
        .await
        .map_err(|_| MigrationFailure::Apply)
}

async fn set_migration_timeouts(
    connection: &mut PgConnection,
    deadline: Option<Instant>,
    local: bool,
) -> Result<(), MigrationFailure> {
    if let Some(deadline_at) = deadline {
        let millis = compatibility::remaining_timeout_ms(deadline_at)?.to_string();
        sqlx::query(
            "SELECT set_config('lock_timeout', $1, $2),
                    set_config('statement_timeout', $1, $2)",
        )
        .bind(millis)
        .bind(local)
        .execute(connection)
        .await
        .map_err(|error| {
            compatibility::database_failure(deadline, &error, MigrationFailure::Apply)
        })?;
    }
    Ok(())
}

async fn validate_and_apply(
    connection: &mut PgConnection,
    migrations: &Migrator,
    deadline: Option<Instant>,
) -> Result<(), MigrationFailure> {
    let entries: Vec<(String, bool)> = sqlx::query_as(
        "SELECT c.relname::text, c.relkind IN ('r', 'p') FROM pg_class c
         JOIN pg_namespace n ON n.oid = c.relnamespace
         WHERE n.nspname = current_schema() AND c.relkind IN ('r', 'p', 'v', 'm', 'f', 'S')",
    )
    .fetch_all(&mut *connection)
    .await
    .map_err(|error| compatibility::database_failure(deadline, &error, MigrationFailure::Apply))?;
    let relations = compatibility::Relations::classify(&entries, migrations);
    if relations.history_exists {
        let unsuccessful: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM _sqlx_migrations WHERE success IS DISTINCT FROM TRUE)",
        )
        .fetch_one(&mut *connection)
        .await
        .map_err(|error| {
            compatibility::database_failure(deadline, &error, MigrationFailure::InvalidHistory)
        })?;
        if unsuccessful {
            return Err(MigrationFailure::InvalidHistory);
        }
    }
    let metadata = if relations.metadata_exists {
        Some(
            sqlx::query_as(
                "SELECT singleton, minimum_generation FROM azami_ledger_compatibility LIMIT 2",
            )
            .fetch_all(&mut *connection)
            .await
            .map_err(|error| {
                compatibility::database_failure(deadline, &error, MigrationFailure::InvalidMetadata)
            })?,
        )
    } else {
        None
    };

    let plan = compatibility::plan(
        &mut *connection,
        crate::Backend::Postgres,
        migrations,
        &relations,
        metadata,
        deadline,
    )
    .await?;
    compatibility::apply::<sqlx::Postgres>(
        connection,
        migrations,
        plan,
        deadline,
        move |connection| Box::pin(set_migration_timeouts(connection, deadline, true)),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MigrationMode, Storage};
    use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
    use std::time::Duration;

    #[test]
    fn resolver_error_uses_a_redacted_connection_cause() {
        let options = PgConnectOptions::new();
        let error = sqlx::Error::Io(std::io::Error::other(
            "failed to lookup address information: private-value",
        ));
        let cause = connection_failure(error, &options);
        assert_eq!(cause, ConnectionFailure::NameResolution);
        assert!(!cause.retry_safe());
        assert!(!cause.to_string().contains("private-value"));
    }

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
    async fn postgres_rejects_applied_migration_without_event_table() {
        let url = super::test_postgres_url("AZAMI_TEST_POSTGRES_URL")
            .expect("The PostgreSQL storage tests need a validated disposable database URL.");
        let options: PgConnectOptions = url.parse().unwrap();
        let setup = super::connect(&url).await.unwrap();
        sqlx::query("CREATE SCHEMA azami_incomplete_restore")
            .execute(&setup)
            .await
            .unwrap();
        let pool = schema_pool(&options, "azami_incomplete_restore").await;
        crate::migration_tests::missing_event_table_cases!(&pool, &MIGRATIONS, migrate_with);
    }

    #[tokio::test]
    #[ignore = "requires the disposable PostgreSQL service supplied by CI"]
    async fn postgres_formation_schema_preserves_the_worker_registration_baseline() {
        let url = super::test_postgres_url("AZAMI_TEST_POSTGRES_URL")
            .expect("The PostgreSQL storage tests need a validated disposable database URL.");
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

        let formation = Migrator {
            migrations: MIGRATIONS
                .iter()
                .filter(|migration| migration.version <= 3)
                .cloned()
                .collect::<Vec<_>>()
                .into(),
            ..Migrator::DEFAULT
        };
        migrate(&fresh, startup()).await.unwrap();
        migrate_with(&upgrade, &formation, startup()).await.unwrap();
        for mode in [startup(), None] {
            assert_eq!(
                migrate(&upgrade, mode).await,
                Err(MigrationFailure::FreshLedgerRequired)
            );
        }
        assert!(
            sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM azami_active_team_names")
                .fetch_one(&upgrade)
                .await
                .is_err()
        );
        let version: i64 = sqlx::query_scalar("SELECT MAX(version) FROM _sqlx_migrations")
            .fetch_one(&upgrade)
            .await
            .unwrap();
        assert_eq!(version, 3);
        for pool in [&fresh, &upgrade] {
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
    async fn postgres_migration_timeouts_do_not_hide_other_sqlstates() {
        let url = super::test_postgres_url("AZAMI_TEST_POSTGRES_URL")
            .expect("The PostgreSQL storage tests need a validated disposable database URL.");
        let pool = super::connect(&url).await.unwrap();
        for (statement, expected) in [
            (
                "DO $$ BEGIN RAISE SQLSTATE '42501'; END $$",
                MigrationFailure::Apply,
            ),
            (
                "DO $$ BEGIN RAISE SQLSTATE '22021'; END $$",
                MigrationFailure::Apply,
            ),
            (
                "DO $$ BEGIN RAISE SQLSTATE '55P03'; END $$",
                MigrationFailure::StartupTimeout,
            ),
            (
                "DO $$ BEGIN RAISE SQLSTATE '57014'; END $$",
                MigrationFailure::StartupTimeout,
            ),
        ] {
            let error = sqlx::query(statement).execute(&pool).await.unwrap_err();
            assert_eq!(
                compatibility::database_failure(
                    Some(Instant::now() + Duration::from_secs(1)),
                    &error,
                    MigrationFailure::Apply,
                ),
                expected,
                "{statement}"
            );
            assert_eq!(
                compatibility::database_failure(None, &error, MigrationFailure::Apply),
                MigrationFailure::Apply
            );
        }
    }

    #[tokio::test]
    #[ignore = "requires the disposable PostgreSQL service supplied by CI"]
    async fn postgres_additive_startup_preserves_the_previous_image() {
        let url = super::test_postgres_url("AZAMI_TEST_POSTGRES_URL")
            .expect("The PostgreSQL storage tests need a validated disposable database URL.");
        let options: PgConnectOptions = url.parse().unwrap();
        let setup = super::connect(&url).await.unwrap();
        // The writer lock is database-wide. Isolate this deliberately blocked
        // migration from other contract tests, including their reader leases.
        sqlx::query("CREATE DATABASE azami_additive_startup")
            .execute(&setup)
            .await
            .unwrap();
        #[expect(
            clippy::disallowed_methods,
            reason = "The test owns a disposable database."
        )]
        let pool = PgPoolOptions::new()
            .connect_with(options.database("azami_additive_startup"))
            .await
            .unwrap();
        crate::migration_tests::additive_startup_cases!(
            &pool,
            &MIGRATIONS,
            migrate_with,
            "BEGIN",
            "LOCK TABLE azami_old IN ACCESS EXCLUSIVE MODE"
        );
        pool.close().await;
        sqlx::query("DROP DATABASE azami_additive_startup")
            .execute(&setup)
            .await
            .unwrap();
    }

    #[tokio::test]
    #[ignore = "requires the disposable PostgreSQL service supplied by CI"]
    async fn postgres_connects_and_migrates() {
        let url = super::test_postgres_url("AZAMI_TEST_POSTGRES_URL")
            .expect("The PostgreSQL storage tests need a validated disposable database URL.");
        let options: PgConnectOptions = url.parse().expect("Expected a PostgreSQL URL");
        let setup = super::connect(&url).await.unwrap();
        sqlx::query("CREATE SCHEMA azami_migration_contract")
            .execute(&setup)
            .await
            .unwrap();

        let pool = schema_pool(&options, "azami_migration_contract").await;
        crate::migration_tests::ledger_cases!(&pool, &MIGRATIONS, migrate_with);
        let storage = Storage::from_pool(crate::Pool::Postgres(pool));
        storage
            .migrate(MigrationMode::Startup {
                budget: Duration::from_secs(10),
            })
            .await
            .expect_err("Malformed metadata must prevent readiness");
    }
}
