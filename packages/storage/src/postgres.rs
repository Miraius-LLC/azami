use crate::writer_diagnostics::{WriterDiagnostics, writer_entry};
use crate::{ConnectionFailure, MigrationFailure, compatibility};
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

/// An empty, independently owned database on the disposable PostgreSQL service.
pub struct PostgresDatabase {
    name: String,
    url: String,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
    worker: Option<std::thread::JoinHandle<Result<(), PostgresDatabaseError>>>,
}

const POSTGRES_ADMIN_URL: &str = "AZAMI_TEST_POSTGRES_ADMIN_URL";
const POSTGRES_FIXTURE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

/// Failure to provision or remove an isolated PostgreSQL fixture.
#[derive(Debug, thiserror::Error)]
pub enum PostgresDatabaseError {
    #[error(transparent)]
    Target(#[from] PostgresTestTargetError),
    #[error("could not generate a PostgreSQL fixture database name")]
    Name,
    #[error("could not start the PostgreSQL fixture worker")]
    Worker(#[source] std::io::Error),
    #[error("the PostgreSQL fixture worker stopped unexpectedly")]
    WorkerExited,
    #[error("could not connect to or lock the PostgreSQL fixture: {0}")]
    Connect(#[source] sqlx::Error),
    #[error("could not create the disposable PostgreSQL database: {0}")]
    Create(#[source] sqlx::Error),
    #[error("could not remove the disposable PostgreSQL database: {0}")]
    Drop(#[source] sqlx::Error),
    #[error("the PostgreSQL fixture operation {0} timed out")]
    Timeout(&'static str),
    #[error("{create}; checking and cleaning up after CREATE also failed: {recovery}")]
    CreateRecovery {
        #[source]
        create: Box<PostgresDatabaseError>,
        recovery: Box<PostgresDatabaseError>,
    },
}

impl PostgresDatabase {
    /// Create a fresh database from PostgreSQL's pristine template.
    ///
    /// # Errors
    ///
    /// The administrative URL must point to a disposable cluster, and its
    /// user must be allowed to create databases.
    pub async fn create() -> Result<Self, PostgresDatabaseError> {
        let admin_url = test_postgres_url(POSTGRES_ADMIN_URL)?;
        let mut random = [0; 16];
        getrandom::fill(&mut random).map_err(|_| PostgresDatabaseError::Name)?;
        // SQL identifiers cannot be bound. The suffix is always lowercase hex.
        let name = format!("azami_test_{}", hex::encode(random));
        let mut url =
            url::Url::parse(&admin_url).map_err(|_| PostgresTestTargetError::InvalidUrl)?;
        url.set_path(&format!("/{name}"));
        if url.query_pairs().any(|(key, _)| key == "dbname") {
            // SQLx applies query parameters after the path.
            let options = url
                .query_pairs()
                .into_owned()
                .filter(|(key, _)| key != "dbname")
                .collect::<Vec<_>>();
            url.set_query(None);
            if !options.is_empty() {
                url.query_pairs_mut().extend_pairs(options);
            }
        }
        let (ready, created) = tokio::sync::oneshot::channel();
        let (stop, stopped) = tokio::sync::oneshot::channel();
        // Hold a maintenance connection from creation through cleanup. A
        // separate runtime can finish the DROP while the test unwinds.
        let worker_name = name.clone();
        let worker = std::thread::Builder::new()
            .name("postgres-fixture".into())
            .spawn(move || {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(PostgresDatabaseError::Worker)?;
                runtime.block_on(maintain_postgres_fixture(
                    &admin_url,
                    &worker_name,
                    ready,
                    stopped,
                ))
            })
            .map_err(PostgresDatabaseError::Worker)?;
        let mut fixture = Self {
            name,
            url: url.into(),
            stop: Some(stop),
            worker: Some(worker),
        };
        if created.await.is_err() {
            fixture.finish()?;
            return Err(PostgresDatabaseError::WorkerExited);
        }
        Ok(fixture)
    }

    /// The fixture URL, for use by pools and test subprocesses.
    #[must_use]
    pub fn url(&self) -> &str {
        &self.url
    }

    fn finish(&mut self) -> Result<(), PostgresDatabaseError> {
        drop(self.stop.take());
        if let Some(worker) = self.worker.take() {
            worker
                .join()
                .map_err(|_| PostgresDatabaseError::WorkerExited)??;
        }
        Ok(())
    }
}

impl Drop for PostgresDatabase {
    fn drop(&mut self) {
        if let Err(error) = self.finish() {
            if std::thread::panicking() {
                eprintln!(
                    "PostgreSQL fixture {} cleanup also failed: {error}",
                    self.name
                );
            } else {
                panic!("PostgreSQL fixture {} cleanup failed: {error}", self.name);
            }
        }
    }
}

async fn connect_fixture_admin(
    url: &str,
    name: &str,
) -> Result<PgConnection, PostgresDatabaseError> {
    tokio::time::timeout(POSTGRES_FIXTURE_TIMEOUT, async {
        let mut admin = PgConnection::connect(url).await?;
        // Recovery waits for the old session's CREATE to settle before
        // looking up this exact fixture name.
        sqlx::query("SELECT pg_advisory_lock(hashtextextended($1, 0))")
            .bind(name)
            .execute(&mut admin)
            .await?;
        Ok(admin)
    })
    .await
    .map_err(|_| PostgresDatabaseError::Timeout("connect"))?
    .map_err(PostgresDatabaseError::Connect)
}

async fn maintain_postgres_fixture(
    url: &str,
    name: &str,
    ready: tokio::sync::oneshot::Sender<()>,
    stopped: tokio::sync::oneshot::Receiver<()>,
) -> Result<(), PostgresDatabaseError> {
    let admin = connect_fixture_admin(url, name).await?;
    let mut admin = create_postgres_fixture(admin, url, name, async |admin| {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "CREATE DATABASE {name} TEMPLATE template0"
        )))
        .execute(admin)
        .await
        .map(|_| ())
    })
    .await?;
    let _ = ready.send(());
    let _ = stopped.await;
    drop_postgres_fixture(&mut admin, name).await
}

async fn create_postgres_fixture(
    mut admin: PgConnection,
    url: &str,
    name: &str,
    create: impl AsyncFnOnce(&mut PgConnection) -> Result<(), sqlx::Error>,
) -> Result<PgConnection, PostgresDatabaseError> {
    use PostgresDatabaseError as Error;

    let original_error =
        match tokio::time::timeout(POSTGRES_FIXTURE_TIMEOUT, create(&mut admin)).await {
            Ok(Ok(())) => return Ok(admin),
            Ok(Err(error)) if !postgres_create_outcome_unknown(&error) => {
                return Err(Error::Create(error));
            }
            Ok(Err(error)) => Error::Create(error),
            Err(_) => Error::Timeout("create"),
        };

    drop(admin);
    match recover_postgres_fixture(url, name).await {
        Ok(()) => Err(original_error),
        Err(recovery) => Err(Error::CreateRecovery {
            create: Box::new(original_error),
            recovery: Box::new(recovery),
        }),
    }
}

fn postgres_create_outcome_unknown(error: &sqlx::Error) -> bool {
    use sqlx::postgres::{PgDatabaseError, PgSeverity};

    match error {
        sqlx::Error::Io(_) | sqlx::Error::Protocol(_) => true,
        sqlx::Error::Database(error) => {
            matches!(error.code().as_deref(), Some("08007" | "40003"))
                || error
                    .try_downcast_ref::<PgDatabaseError>()
                    .is_some_and(|error| {
                        matches!(error.severity(), PgSeverity::Fatal | PgSeverity::Panic)
                    })
        }
        _ => false,
    }
}

async fn recover_postgres_fixture(url: &str, name: &str) -> Result<(), PostgresDatabaseError> {
    use PostgresDatabaseError as Error;

    let mut admin = connect_fixture_admin(url, name).await?;
    let owned = tokio::time::timeout(
        POSTGRES_FIXTURE_TIMEOUT,
        sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT FROM pg_catalog.pg_database
                             WHERE datname = $1 AND pg_get_userbyid(datdba) = current_user)",
        )
        .bind(name)
        .fetch_one(&mut admin),
    )
    .await
    .map_err(|_| Error::Timeout("identify a database after failed CREATE"))?
    .map_err(Error::Drop)?;
    if owned {
        drop_postgres_fixture(&mut admin, name).await?;
    }
    Ok(())
}

async fn drop_postgres_fixture(
    admin: &mut PgConnection,
    name: &str,
) -> Result<(), PostgresDatabaseError> {
    tokio::time::timeout(
        POSTGRES_FIXTURE_TIMEOUT,
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "DROP DATABASE {name} WITH (FORCE)"
        )))
        .execute(admin),
    )
    .await
    .map_err(|_| PostgresDatabaseError::Timeout("drop"))?
    .map_err(PostgresDatabaseError::Drop)?;
    Ok(())
}

#[cfg(any(test, feature = "test-fixtures"))]
pub(crate) async fn direct_delivery_fixture_url(schema: &str, create: &'static str) -> String {
    let url = test_postgres_url("AZAMI_TEST_POSTGRES_URL")
        .expect("a disposable PostgreSQL test database");
    let mut connection = PgConnection::connect(&url)
        .await
        .expect("connect to the fixture database");
    sqlx::query(create)
        .execute(&mut connection)
        .await
        .expect("create the fixture schema");
    let mut url = url::Url::parse(&url).expect("validated fixture URL");
    url.query_pairs_mut()
        .append_pair("options", &format!("-csearch_path={schema}"));
    url.into()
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
    use super::validate_postgres_test_url;

    #[tokio::test]
    #[ignore = "preflight for cargo xtask check --postgres"]
    async fn check_postgres_test_targets() {
        use sqlx::{Connection, PgConnection};

        let database = crate::PostgresDatabase::create().await.unwrap();
        let mut fixture = PgConnection::connect(database.url()).await.unwrap();
        let ready: bool = sqlx::query_scalar(
            "SELECT datname = $1
                 AND pg_get_userbyid(datdba) = current_user
                 AND has_schema_privilege(current_user, 'public', 'CREATE')
                 AND NOT EXISTS (
                     SELECT 1 FROM pg_catalog.pg_tables WHERE schemaname = 'public'
                 )
             FROM pg_catalog.pg_database WHERE datname = current_database()",
        )
        .bind(&database.name)
        .fetch_one(&mut fixture)
        .await
        .unwrap();
        assert!(ready, "expected an empty database owned by the test user");
    }

    #[tokio::test]
    #[ignore = "requires a disposable PostgreSQL service"]
    async fn postgres_fixture_cleanup_failure_fails_the_test() {
        use sqlx::{Connection, PgConnection};

        let database = crate::PostgresDatabase::create().await.unwrap();
        let admin_url = crate::test_postgres_url(super::POSTGRES_ADMIN_URL).unwrap();
        let mut admin = PgConnection::connect(&admin_url).await.unwrap();
        // Force the fixture's own DROP to fail without leaving a database behind.
        super::drop_postgres_fixture(&mut admin, &database.name)
            .await
            .unwrap();
        let cleanup = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(database)));
        let message = cleanup.unwrap_err().downcast::<String>().unwrap();
        assert!(message.contains("cleanup failed"), "{message}");
    }

    #[tokio::test]
    #[ignore = "requires a disposable PostgreSQL service"]
    async fn postgres_fixture_recovers_only_the_uncertain_create() {
        use super::PostgresDatabaseError as Error;
        use sqlx::Connection as _;

        let peer = crate::PostgresDatabase::create().await.unwrap();
        let name = format!("{}_uncertain", peer.name);
        let url = crate::test_postgres_url(super::POSTGRES_ADMIN_URL).unwrap();
        let admin = super::connect_fixture_admin(&url, &name).await.unwrap();
        let result = super::create_postgres_fixture(admin, &url, &name, async |admin| {
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "CREATE DATABASE {name} TEMPLATE template0"
            )))
            .execute(admin)
            .await?;
            Err(lost_create_reply())
        })
        .await;
        assert!(matches!(result, Err(Error::Create(sqlx::Error::Io(_)))));
        let mut admin = sqlx::PgConnection::connect(&url).await.unwrap();
        let remaining: Vec<String> = sqlx::query_scalar(
            "SELECT datname::text FROM pg_catalog.pg_database WHERE datname IN ($1, $2)",
        )
        .bind(&name)
        .bind(&peer.name)
        .fetch_all(&mut admin)
        .await
        .unwrap();
        assert_eq!(remaining, [peer.name.as_str()]);
    }

    #[tokio::test]
    #[ignore = "requires a disposable PostgreSQL service"]
    async fn postgres_fixture_returns_confirmed_create_error_without_reconnecting() {
        use super::PostgresDatabaseError as Error;

        let peer = crate::PostgresDatabase::create().await.unwrap();
        let name = format!("{}_rejected", peer.name);
        let url = crate::test_postgres_url(super::POSTGRES_ADMIN_URL).unwrap();
        let admin = super::connect_fixture_admin(&url, &name).await.unwrap();
        let result = super::create_postgres_fixture(admin, "invalid URL", &name, async |admin| {
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "CREATE DATABASE {name} TEMPLATE {name}"
            )))
            .execute(admin)
            .await
            .map(|_| ())
        })
        .await;
        assert!(
            matches!(result, Err(Error::Create(sqlx::Error::Database(error)))
            if error.code().as_deref() == Some("3D000"))
        );
    }

    #[tokio::test]
    #[ignore = "requires a disposable PostgreSQL service"]
    async fn postgres_fixture_reports_both_create_and_recovery_errors() {
        use super::PostgresDatabaseError as Error;

        let peer = crate::PostgresDatabase::create().await.unwrap();
        let name = format!("{}_lost", peer.name);
        let url = crate::test_postgres_url(super::POSTGRES_ADMIN_URL).unwrap();
        let admin = super::connect_fixture_admin(&url, &name).await.unwrap();
        let result = super::create_postgres_fixture(admin, "invalid URL", &name, async |_| {
            Err(lost_create_reply())
        })
        .await;
        let Err(Error::CreateRecovery { create, recovery }) = result else {
            panic!("expected both CREATE and recovery errors");
        };
        assert!(matches!(*create, Error::Create(sqlx::Error::Io(_))));
        assert!(matches!(
            *recovery,
            Error::Connect(sqlx::Error::Configuration(_))
        ));
    }

    fn lost_create_reply() -> sqlx::Error {
        std::io::Error::new(std::io::ErrorKind::ConnectionReset, "lost CREATE reply").into()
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

#[cfg(test)]
pub(crate) static HISTORICAL_MIGRATIONS: Migrator =
    sqlx::migrate!("./tests/fixtures/pre-baseline/postgres");

pub(crate) static MIGRATIONS: Migrator = sqlx::migrate!("./migrations/postgres");

#[cfg(test)]
mod admission_tests;

fn ledger_options(url: &url::Url) -> Result<PgConnectOptions, ConnectionFailure> {
    PgConnectOptions::from_url(url).map_err(|_| ConnectionFailure::InvalidConfiguration)
}

fn ledger_database(options: &PgConnectOptions) -> &str {
    options
        .get_database()
        .unwrap_or_else(|| options.get_username())
}

/// Resolve the PostgreSQL Ledger's database, role and transport without opening
/// a connection. The selector omits credentials and TLS material.
///
/// # Errors
/// Rejects invalid PostgreSQL connection settings.
pub fn postgres_ledger_selector(raw: &str) -> Result<Vec<u8>, ConnectionFailure> {
    use sha2::{Digest as _, Sha256};

    let url = url::Url::parse(raw).map_err(|_| ConnectionFailure::InvalidConfiguration)?;
    let options = ledger_options(&url)?;
    let host = options.get_host();
    let socket = options
        .get_socket()
        .map(std::path::PathBuf::as_path)
        .or_else(|| host.starts_with('/').then(|| std::path::Path::new(host)));
    let endpoint = if let Some(socket) = socket {
        (
            "unix",
            std::path::absolute(socket)
                .map_err(|_| ConnectionFailure::InvalidConfiguration)?
                .to_string_lossy()
                .into_owned(),
        )
    } else {
        let address = std::env::var("PGHOSTADDR").ok();
        (
            "tcp",
            effective_hostaddr(&url, address.as_deref())
                .map_or_else(|| host.to_owned(), |ip| ip.to_string()),
        )
    };
    // Startup options can select a different Ledger schema. Keep only their
    // digest in the selector, since other session options can contain secrets.
    let startup_options = options
        .get_options()
        .map(|value| <[u8; 32]>::from(Sha256::digest(value)));
    serde_json::to_vec(&(
        endpoint,
        options.get_port(),
        ledger_database(&options),
        options.get_username(),
        startup_options,
    ))
    .map_err(|_| ConnectionFailure::InvalidConfiguration)
}

fn effective_hostaddr(url: &url::Url, inherited: Option<&str>) -> Option<std::net::IpAddr> {
    let explicit = url
        .query_pairs()
        .filter(|(key, _)| key == "hostaddr")
        .last();
    explicit.map_or_else(
        || inherited.and_then(|address| address.parse().ok()),
        |(_, address)| address.parse().ok(),
    )
}

#[expect(
    clippy::disallowed_methods,
    reason = "The PostgreSQL adapter owns its pool."
)]
pub(super) async fn connect(url: &str) -> Result<PgPool, ConnectionFailure> {
    let url = url::Url::parse(url).map_err(|_| ConnectionFailure::InvalidConfiguration)?;
    let options = ledger_options(&url)?;
    let database = ledger_database(&options);
    // The pool retries connection refusals until its deadline and masks the
    // I/O cause. Use a single handshake to validate this deployment's settings.
    let classify = |error| connection_failure(error, &options);
    let mut connection = options.connect().await.map_err(classify)?;
    let target = LedgerTarget::resolve(&mut connection, database).await?;
    connection.close().await.map_err(classify)?;
    PgPoolOptions::new()
        .after_connect(move |connection, _| {
            let target = target.clone();
            Box::pin(async move { target.bind(connection).await })
        })
        .connect_with(options.clone())
        .await
        .map_err(classify)
}

#[derive(Clone)]
struct LedgerTarget {
    database: String,
    schema: String,
    oid: i64,
}

impl LedgerTarget {
    async fn resolve(
        connection: &mut PgConnection,
        database: &str,
    ) -> Result<Self, ConnectionFailure> {
        let (role, path, default): (String, String, bool) = sqlx::query_as(
            "SELECT current_user::text, setting, source = 'default'
             FROM pg_catalog.pg_settings
             WHERE name = 'search_path' AND pg_catalog.current_database() = $1",
        )
        .bind(database)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| ConnectionFailure::InvalidSchema)?
        .ok_or(ConnectionFailure::InvalidSchema)?;

        let schema = if default && path == r#""$user", public"# {
            if Self::usable_namespace(connection, &role).await?.is_some() {
                role
            } else {
                "public".to_owned()
            }
        } else {
            let schema = Self::first_configured_schema(connection, &path).await?;
            if schema == "$user" { role } else { schema }
        };
        let oid = Self::usable_namespace(connection, &schema)
            .await?
            .ok_or(ConnectionFailure::InvalidSchema)?;
        Ok(Self {
            database: database.to_owned(),
            schema,
            oid,
        })
    }

    async fn first_configured_schema(
        connection: &mut PgConnection,
        path: &str,
    ) -> Result<String, ConnectionFailure> {
        // Read the first configured identifier before PostgreSQL resolves away
        // missing namespaces. Quoted identifiers may contain commas.
        let names: Vec<String> = sqlx::query_scalar(
            r#"SELECT pg_catalog.parse_ident(
                substring($1 from '^\s*("(?:[^"]|"")*"|[^,]+)'), true)"#,
        )
        .bind(path)
        .fetch_one(connection)
        .await
        .map_err(|_| ConnectionFailure::InvalidSchema)?;
        match names.as_slice() {
            [name] => Ok(name.clone()),
            _ => Err(ConnectionFailure::InvalidSchema),
        }
    }

    async fn usable_namespace(
        connection: &mut PgConnection,
        schema: &str,
    ) -> Result<Option<i64>, ConnectionFailure> {
        if schema.starts_with("pg_") || schema == "information_schema" {
            return Err(ConnectionFailure::InvalidSchema);
        }
        sqlx::query_scalar(
            "SELECT oid::bigint FROM pg_catalog.pg_namespace
             WHERE nspname = $1 AND pg_catalog.has_schema_privilege(oid, 'USAGE')",
        )
        .bind(schema)
        .fetch_optional(connection)
        .await
        .map_err(|_| ConnectionFailure::InvalidSchema)
    }

    async fn bind(&self, connection: &mut PgConnection) -> Result<(), sqlx::Error> {
        let bound: Option<String> = sqlx::query_scalar(
            "/* Bind the new Ledger connection to its verified target. */
             SELECT pg_catalog.set_config(
                 'search_path', pg_catalog.format('%I, pg_temp', nspname), false
             )
             FROM pg_catalog.pg_namespace
             WHERE pg_catalog.current_database() = $1
               AND nspname = $2 AND oid::bigint = $3
               AND pg_catalog.has_schema_privilege(oid, 'USAGE')",
        )
        .bind(&self.database)
        .bind(&self.schema)
        .bind(self.oid)
        .fetch_optional(connection)
        .await?;
        bound
            .map(|_| ())
            .ok_or_else(|| sqlx::Error::Configuration(Box::new(ConnectionFailure::InvalidSchema)))
    }
}

fn connection_failure(error: sqlx::Error, options: &PgConnectOptions) -> ConnectionFailure {
    use ConnectionFailure as Cause;
    match error {
        sqlx::Error::Configuration(error) => error
            .downcast_ref::<ConnectionFailure>()
            .copied()
            .unwrap_or(Cause::InvalidConfiguration),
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

// These keys are separate from SQLx's migration session lock.
const LEDGER_WRITER_LOCK_CLASS: i32 = 1096433997;
const LEDGER_WRITER_LOCK_OBJECT: i32 = 1;

/// Serialize ledger writes until the caller's PostgreSQL transaction ends.
pub(super) async fn lock_ledger_writer(connection: &mut PgConnection) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT pg_advisory_xact_lock($1, $2)")
        .bind(LEDGER_WRITER_LOCK_CLASS)
        .bind(LEDGER_WRITER_LOCK_OBJECT)
        .execute(connection)
        .await?;
    Ok(())
}

pub(super) async fn try_lock_ledger_writer(
    connection: &mut PgConnection,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT pg_try_advisory_xact_lock($1, $2)")
        .bind(LEDGER_WRITER_LOCK_CLASS)
        .bind(LEDGER_WRITER_LOCK_OBJECT)
        .fetch_one(connection)
        .await
}

pub(super) async fn migrate_diagnosed(
    pool: &PgPool,
    deadline: Option<Instant>,
    diagnostics: &WriterDiagnostics,
) -> Result<(), MigrationFailure> {
    let first = migrate_with_diagnostics(pool, &MIGRATIONS, deadline, diagnostics).await;
    compatibility::reconcile_commit(
        first,
        migrate_with_diagnostics(pool, &MIGRATIONS, deadline, diagnostics),
    )
    .await
}

#[cfg(test)]
async fn migrate(pool: &PgPool, deadline: Option<Instant>) -> Result<(), MigrationFailure> {
    migrate_diagnosed(pool, deadline, &WriterDiagnostics::default()).await
}

#[cfg(test)]
pub(crate) async fn migrate_with(
    pool: &PgPool,
    migrations: &Migrator,
    deadline: Option<Instant>,
) -> Result<(), MigrationFailure> {
    migrate_with_diagnostics(pool, migrations, deadline, &WriterDiagnostics::default()).await
}

async fn migrate_with_diagnostics(
    pool: &PgPool,
    migrations: &Migrator,
    deadline: Option<Instant>,
    diagnostics: &WriterDiagnostics,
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
    let mut writer = None;
    let result = compatibility::within_startup(deadline, async {
        set_migration_timeouts(&mut transaction, deadline, true).await?;
        // Match the runtime writer lock while changing the ledger schema.
        let ((), hold) = diagnostics
            .acquire(writer_entry!(), lock_ledger_writer(&mut transaction))
            .await
            .map_err(failed)?;
        writer = Some(hold);
        validate_and_apply(&mut transaction, migrations, deadline).await?;
        set_migration_timeouts(&mut transaction, deadline, true).await
    })
    .await
    .and_then(|()| {
        if deadline.is_some_and(|deadline| deadline <= Instant::now()) {
            return Err(MigrationFailure::StartupTimeout);
        }
        Ok(())
    });
    if let Err(failure) = result {
        let rollback = transaction.rollback();
        match writer {
            Some(writer) => writer.complete(false, rollback).await,
            None => rollback.await,
        }
        .map_err(failed)?;
        return Err(failure);
    }
    let commit = transaction.commit();
    match writer {
        Some(writer) => writer.complete(true, commit).await,
        None => commit.await,
    }
    .map_err(|error| compatibility::commit_failure(deadline, &error))?;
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

pub(crate) const MIGRATION_HISTORY_QUERY: &str =
    "SELECT version, checksum, success FROM _sqlx_migrations ORDER BY version";

async fn validate_release(
    connection: &mut PgConnection,
    migrations: &Migrator,
    deadline: Option<Instant>,
) -> Result<(), MigrationFailure> {
    let plan = compatibility::release_plan(migrations, crate::Backend::Postgres)?;
    let fail = |failure| {
        move |error: sqlx::Error| compatibility::database_failure(deadline, &error, failure)
    };
    let (history_exists, occupied): (bool, bool) = sqlx::query_as(
        "SELECT EXISTS (
              SELECT 1 FROM pg_catalog.pg_class
              WHERE relnamespace = n.oid AND relname = '_sqlx_migrations' AND relkind = 'r'
          ), EXISTS (SELECT 1 FROM pg_catalog.pg_depend
              WHERE refclassid = 'pg_catalog.pg_namespace'::pg_catalog.regclass AND refobjid = n.oid)
         FROM pg_catalog.pg_namespace n WHERE n.nspname = current_schema()",
    )
    .fetch_one(&mut *connection).await.map_err(fail(MigrationFailure::UnrecognizedLedger))?;

    if !occupied && !history_exists {
        if deadline.is_some_and(|end| {
            compatibility::POSTGRES_BASELINE_BOUND > end.saturating_duration_since(Instant::now())
        }) {
            return Err(MigrationFailure::StartupBudgetInsufficient);
        }
        set_migration_timeouts(connection, deadline, true).await?;
        connection
            .ensure_migrations_table(&migrations.table_name)
            .await
            .map_err(|error| {
                compatibility::migration_error(deadline, error, MigrationFailure::Apply)
            })?;
        for migration in &plan {
            set_migration_timeouts(connection, deadline, true).await?;
            connection
                .apply(&migrations.table_name, migration)
                .await
                .map_err(|error| {
                    compatibility::migration_error(deadline, error, MigrationFailure::Apply)
                })?;
        }
        return Ok(());
    }
    if !history_exists {
        return Err(MigrationFailure::UnrecognizedLedger);
    }
    let records = sqlx::query_as(MIGRATION_HISTORY_QUERY)
        .fetch_all(&mut *connection)
        .await
        .map_err(fail(MigrationFailure::InvalidHistory))?;
    let applied = compatibility::release_history(&records, &plan)?;
    let current = applied >= 2;

    let actual: Vec<String> = sqlx::query_scalar(include_str!("postgres/baseline_catalog.sql"))
        .fetch_all(&mut *connection)
        .await
        .map_err(fail(MigrationFailure::IncompleteSchema))?;
    if !include_str!("postgres/baseline_catalog.txt")
        .lines()
        .all(|entry| {
            let exists = |expected: &str| {
                actual
                    .binary_search_by(|entry| entry.as_str().cmp(expected))
                    .is_ok()
            };
            if !current {
                return exists(entry);
            }
            let mut fields = entry.splitn(4, ", ");
            let (Some(r#"["column""#), Some(table), Some(position), Some(definition)) =
                (fields.next(), fields.next(), fields.next(), fields.next())
            else {
                let retired = entry.contains(r#""azami_worker_registrations_pairing_digest_key""#)
                    || entry
                        .contains(r#""azami_worker_registrations_pairing_expires_at_ms_not_null""#);
                return exists(entry) != retired;
            };
            // pg_dump removes the holes left by DROP COLUMN. Compare retained
            // columns in their logical order on both upgraded and restored Ledgers.
            let new_position = match (table, position) {
                (r#""azami_enrollment_control""#, "4") => "3",
                (r#""azami_enrollment_control""#, "5") => "4",
                (r#""azami_worker_registrations""#, "5") => "3",
                (r#""azami_worker_registrations""#, "6") => "4",
                (r#""azami_worker_registrations""#, "7") => "5",
                (r#""azami_enrollment_control""#, "3")
                | (r#""azami_worker_registrations""#, "3" | "4") => {
                    let prefix = format!(r#"["column", {table}, "#);
                    let name = definition
                        .split_once(", ")
                        .map_or(definition, |(name, _)| name);
                    let field = format!("{name}, ");
                    return !actual.iter().any(|entry| {
                        entry
                            .strip_prefix(&prefix)
                            .and_then(|column| column.split_once(", "))
                            .is_some_and(|(_, definition)| definition.starts_with(&field))
                    });
                }
                _ => return exists(entry),
            };
            exists(&format!(
                r#"["column", {table}, {new_position}, {definition}"#
            ))
        })
    {
        return Err(MigrationFailure::IncompleteSchema);
    }
    let projected = actual.iter().filter_map(|entry| {
        let entry = entry.strip_prefix('[')?;
        let (kind, entry) = entry.split_once(", ")?;
        match kind {
            r#""relation""# => {
                let (name, entry) = entry.split_once(", ")?;
                let kind = if entry.starts_with(r#""r","#) {
                    "table"
                } else if entry.starts_with(r#""i","#) {
                    "index"
                } else {
                    return None;
                };
                Some((kind, name.trim_matches('"')))
            }
            r#""trigger""# => {
                let (_, entry) = entry.split_once(", ")?;
                let (name, _) = entry.split_once(", ")?;
                Some(("trigger", name.trim_matches('"')))
            }
            _ => None,
        }
    });
    if !compatibility::release_objects_present(applied, projected) {
        return Err(MigrationFailure::IncompleteSchema);
    }
    let required: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM azami_enrollment_control WHERE singleton = 1)
         AND EXISTS(SELECT 1 FROM azami_message_body_usage WHERE team = '' AND member = '')",
    )
    .fetch_one(&mut *connection)
    .await
    .map_err(fail(MigrationFailure::IncompleteSchema))?;
    if !required {
        return Err(MigrationFailure::IncompleteSchema);
    }
    let pending = &plan[applied..];
    compatibility::admit_release_suffix(applied, pending, deadline)?;
    for migration in pending {
        set_migration_timeouts(connection, deadline, true).await?;
        connection
            .apply(&migrations.table_name, migration)
            .await
            .map_err(|error| {
                compatibility::migration_error(deadline, error, MigrationFailure::Apply)
            })?;
    }
    Ok(())
}

async fn validate_and_apply(
    connection: &mut PgConnection,
    migrations: &Migrator,
    deadline: Option<Instant>,
) -> Result<(), MigrationFailure> {
    #[cfg(test)]
    if migrations.iter().next().is_some_and(|migration| {
        migration.version != compatibility::release_baseline(crate::Backend::Postgres)
    }) {
        return validate_test_migrations(connection, migrations, deadline).await;
    }
    validate_release(connection, migrations, deadline).await
}

#[cfg(test)]
async fn validate_test_migrations(
    connection: &mut PgConnection,
    migrations: &Migrator,
    deadline: Option<Instant>,
) -> Result<(), MigrationFailure> {
    let entries: Vec<(String, bool)> = sqlx::query_as(
        "SELECT c.relname::text, c.relkind IN ('r', 'p') FROM pg_class c
         JOIN pg_namespace n ON n.oid = c.relnamespace
         WHERE n.nspname = current_schema()
         UNION ALL SELECT '', false FROM pg_catalog.pg_namespace n
         WHERE n.nspname = current_schema() AND EXISTS (
             SELECT 1 FROM pg_catalog.pg_depend
             WHERE refclassid = 'pg_catalog.pg_namespace'::pg_catalog.regclass
               AND refobjid = n.oid
         )",
    )
    .fetch_all(&mut *connection)
    .await
    .map_err(|error| compatibility::database_failure(deadline, &error, MigrationFailure::Apply))?;
    let relations = crate::legacy_migration_fixture::Relations::classify(&entries, migrations);
    if relations.history_exists {
        let unsuccessful: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM _sqlx_migrations WHERE success IS DISTINCT FROM TRUE)",
        )
        .fetch_one(&mut *connection)
        .await
        .map_err(|error| {
            compatibility::database_failure(deadline, &error, relations.unreadable_history())
        })?;
        if unsuccessful {
            return Err(relations.unreadable_history());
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

    let plan = crate::legacy_migration_fixture::plan(
        &mut *connection,
        crate::Backend::Postgres,
        migrations,
        &relations,
        metadata,
        deadline,
    )
    .await?;
    crate::legacy_migration_fixture::apply::<sqlx::Postgres>(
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
    async fn postgres_report_upgrade_preserves_direct_delivery_evidence() {
        let database = crate::PostgresDatabase::create().await.unwrap();
        let url = database.url().to_owned();
        let options: PgConnectOptions = url.parse().unwrap();
        let setup = super::connect(&url).await.unwrap();
        let schema = "azami_direct_report_upgrade";
        sqlx::query("CREATE SCHEMA azami_direct_report_upgrade")
            .execute(&setup)
            .await
            .unwrap();
        let pool = schema_pool(&options, schema).await;
        let previous = Migrator {
            migrations: MIGRATIONS
                .iter()
                .filter(|migration| migration.version <= 18)
                .cloned()
                .collect::<Vec<_>>()
                .into(),
            ..Migrator::DEFAULT
        };
        migrate_with(&pool, &previous, None).await.unwrap();
        sqlx::raw_sql(include_str!(
            "../../../docs/experiments/server/fixtures/direct-report-migration/seed.sql"
        ))
        .execute(&pool)
        .await
        .unwrap();
        let snapshot = || {
            sqlx::query_as::<_, (i64, String)>(
                "SELECT count(*), md5(string_agg(row(delivery_id, kind, team_id, member_id,
                     message_sequence, state, reason, outcome_ms, notice_body, offer_route,
                     started_ms, input_unknown)::text, '' ORDER BY delivery_id))
                 FROM azami_direct_deliveries",
            )
            .fetch_one(&pool)
        };
        let original = snapshot().await.unwrap();
        assert_eq!(original.0, 32_000);
        let mut broken = Migrator {
            migrations: MIGRATIONS.iter().cloned().collect::<Vec<_>>().into(),
            ..Migrator::DEFAULT
        };
        let report_migration = broken
            .migrations
            .to_mut()
            .iter_mut()
            .find(|migration| migration.version == 19)
            .unwrap();
        report_migration.sql = sqlx::SqlStr::from_static(concat!(
            include_str!("../migrations/postgres/0021_direct_report_delivery.sql"),
            "\nSELECT * FROM missing_fixture_table;",
        ));
        assert_eq!(
            migrate_with(&pool, &broken, None).await,
            Err(MigrationFailure::Apply)
        );
        assert_eq!(snapshot().await.unwrap(), original);
        let before: i64 = sqlx::query_scalar("SELECT max(version) FROM _sqlx_migrations")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(before, 18);

        let started = Instant::now();
        migrate(&pool, None).await.unwrap();
        println!(
            "explicit migration events=80000 deliveries=32000 elapsed_ms={:.3}",
            started.elapsed().as_secs_f64() * 1000.
        );
        assert_eq!(snapshot().await.unwrap(), original);
        let version: i64 = sqlx::query_scalar("SELECT max(version) FROM _sqlx_migrations")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(version, 20);
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM azami_pending_window_notices")
                .fetch_one(&pool)
                .await
                .unwrap(),
            0,
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM azami_ledger_events")
                .fetch_one(&pool)
                .await
                .unwrap(),
            80_000,
        );
        sqlx::query("DROP SCHEMA azami_direct_report_upgrade CASCADE")
            .execute(&setup)
            .await
            .unwrap();
    }

    #[tokio::test]
    #[ignore = "requires the disposable PostgreSQL service supplied by CI"]
    async fn postgres_rejects_applied_migration_without_event_table() {
        let database = crate::PostgresDatabase::create().await.unwrap();
        let url = database.url();
        let options: PgConnectOptions = url.parse().unwrap();
        let setup = super::connect(url).await.unwrap();
        sqlx::query("CREATE SCHEMA azami_incomplete_restore")
            .execute(&setup)
            .await
            .unwrap();
        let pool = schema_pool(&options, "azami_incomplete_restore").await;
        crate::migration_tests::missing_event_table_cases!(&pool, &MIGRATIONS, migrate_with);
    }

    #[tokio::test]
    #[ignore = "requires the disposable PostgreSQL service supplied by CI"]
    async fn postgres_authentication_retirement_preserves_registered_workers_and_bootstrap_history()
    {
        let database = crate::PostgresDatabase::create().await.unwrap();
        let url = database.url();
        let options: PgConnectOptions = url.parse().unwrap();
        let control = super::connect(url).await.unwrap();
        sqlx::query("CREATE SCHEMA azami_authentication_retirement")
            .execute(&control)
            .await
            .unwrap();
        let pool = schema_pool(&options, "azami_authentication_retirement").await;
        let mut tx = pool.begin().await.unwrap();
        tx.ensure_migrations_table("_sqlx_migrations")
            .await
            .unwrap();
        tx.apply("_sqlx_migrations", MIGRATIONS.iter().next().unwrap())
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO azami_worker_registrations (node_id, origin, pairing_expires_at_ms, worker_digest, revoked, display_name)
             VALUES ('node', 'https://fixture.example', 0, $1, TRUE, 'Fixture')",
        ).bind([5_u8; 32].as_slice()).execute(&mut *tx).await.unwrap();
        sqlx::query("INSERT INTO azami_enrollment_retired_static VALUES ($1)")
            .bind([7_u8; 32].as_slice())
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let startup = || Some(Instant::now() + Duration::from_secs(10));
        assert_eq!(
            migrate(&pool, startup()).await,
            Err(MigrationFailure::RequiresMigration)
        );
        let previous: Vec<i64> =
            sqlx::query_scalar("SELECT version FROM _sqlx_migrations ORDER BY version")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(previous, [16]);
        migrate(&pool, None).await.unwrap();
        migrate(&pool, startup()).await.unwrap();
        let versions: Vec<i64> =
            sqlx::query_scalar("SELECT version FROM _sqlx_migrations ORDER BY version")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(versions, [16, 17, 18, 19, 20, 21, 22]);
        let actual: (String, String, Vec<u8>, bool, String) = sqlx::query_as(
            "SELECT node_id, origin, worker_digest, revoked, display_name FROM azami_worker_registrations",
        ).fetch_one(&pool).await.unwrap();
        assert_eq!(
            actual,
            (
                "node".into(),
                "https://fixture.example".into(),
                vec![5; 32],
                true,
                "Fixture".into()
            )
        );
        let retired: Vec<u8> = sqlx::query_scalar("SELECT id FROM azami_enrollment_retired_static")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(retired, [7; 32]);
        pool.close().await;
        sqlx::query("DROP SCHEMA azami_authentication_retirement CASCADE")
            .execute(&control)
            .await
            .unwrap();
    }

    #[tokio::test]
    #[ignore = "requires a dedicated disposable PostgreSQL fixture"]
    async fn postgres_direct_delivery_upgrades_0015_without_rewriting_events() {
        let database = crate::PostgresDatabase::create().await.unwrap();
        let url = database.url().to_owned();
        let options: PgConnectOptions = url.parse().unwrap();
        let setup = super::connect(&url).await.unwrap();
        let previous = Migrator {
            migrations: HISTORICAL_MIGRATIONS
                .iter()
                .filter(|entry| entry.version <= 15)
                .cloned()
                .collect::<Vec<_>>()
                .into(),
            ..Migrator::DEFAULT
        };
        let through_seats = Migrator {
            migrations: HISTORICAL_MIGRATIONS
                .iter()
                .filter(|entry| entry.version <= 16)
                .cloned()
                .collect::<Vec<_>>()
                .into(),
            ..Migrator::DEFAULT
        };
        let sample = std::env::var_os("AZAMI_DIRECT_MIGRATION_SAMPLE").is_some();
        let trials = if sample { 3 } else { 1 };
        let schemas = [
            (
                "azami_direct_upgrade_1",
                "CREATE SCHEMA azami_direct_upgrade_1",
            ),
            (
                "azami_direct_upgrade_2",
                "CREATE SCHEMA azami_direct_upgrade_2",
            ),
            (
                "azami_direct_upgrade_3",
                "CREATE SCHEMA azami_direct_upgrade_3",
            ),
        ];
        for (index, (schema, create)) in schemas.into_iter().take(trials).enumerate() {
            sqlx::query(create).execute(&setup).await.unwrap();
            let pool = schema_pool(&options, schema).await;
            migrate_with(&pool, &previous, None).await.unwrap();
            let fixture = if sample {
                r#"
                INSERT INTO azami_ledger_events
                    (event_id, run_id, event_type, schema_version, occurred_at, transition)
                SELECT 'old-' || i, 'team-' || i, 'member_seated_with_actor', 1, 1,
                    jsonb_build_object('member_seated_with_actor', jsonb_build_object(
                        'member', 'member', 'binding', jsonb_build_object(
                            'node_id', 'old', 'pane_id', 'old', 'session_id', 'old'
                        )))::text
                FROM generate_series(1, 1000) i;
                INSERT INTO azami_ledger_events
                    (event_id, run_id, event_type, schema_version, occurred_at, transition)
                SELECT 'rebound-' || i, 'team-' || i, 'member_rebound', 1, 2,
                    jsonb_build_object('member_rebound', jsonb_build_object(
                        'member', 'member', 'binding', jsonb_build_object(
                            'node_id', 'current', 'pane_id', 'pane-' || i, 'session_id', 'session-' || i
                        )))::text
                FROM generate_series(1, 1000) i;
                INSERT INTO azami_ledger_events
                    (event_id, run_id, event_type, schema_version, occurred_at, transition)
                SELECT 'message-' || i, 'team-' || (i % 1000 + 1), 'message_recorded', 1, 3,
                       '{"message_recorded":{"by":"member"}}'
                FROM generate_series(1, 78000) i;
                "#
            } else {
                r#"
                INSERT INTO azami_ledger_events
                    (event_id, run_id, event_type, schema_version, occurred_at, transition)
                VALUES
                    ('old', 'team', 'member_seated_with_actor', 1, 1,
                     '{"member_seated_with_actor":{"member":"member","binding":{"node_id":"old","pane_id":"old","session_id":"old"}}}'),
                    ('rebound', 'team', 'member_rebound', 1, 2,
                     '{"member_rebound":{"member":"member","binding":{"node_id":"current","pane_id":"pane","session_id":"session"}}}'),
                    ('vacated-seed', 'team', 'member_seated_with_actor', 1, 3,
                     '{"member_seated_with_actor":{"member":"vacated","binding":{"node_id":"old","pane_id":"vacated","session_id":"vacated"}}}'),
                    ('vacated', 'team', 'member_unseated', 1, 4, '{"member_unseated":{"member":"vacated"}}'),
                    ('ended-seed', 'ended', 'member_seated_with_actor', 1, 1,
                     '{"member_seated_with_actor":{"member":"ended","binding":{"node_id":"old","pane_id":"ended","session_id":"ended"}}}'),
                    ('ended', 'ended', 'run_ended', 1, 2, '{"run_ended":{}}');
                "#
            };
            sqlx::raw_sql(fixture).execute(&pool).await.unwrap();
            let history = || {
                sqlx::query_as::<_, (i64, Vec<u8>)>(
                    "SELECT version, checksum FROM _sqlx_migrations ORDER BY version",
                )
                .fetch_all(&pool)
            };
            let events = || {
                sqlx::query_as::<_, (i64, String)>(
                "SELECT count(*), md5(string_agg(transition, '' ORDER BY sequence)) FROM azami_ledger_events",
            ).fetch_one(&pool)
            };
            let prefix = history().await.unwrap();
            let original = events().await.unwrap();
            assert_eq!(prefix.last().unwrap().0, 15);
            assert_eq!(original.0, if sample { 80_000 } else { 6 });
            let startup = || Some(Instant::now() + Duration::from_secs(11));
            assert_eq!(
                migrate(&pool, startup()).await,
                Err(MigrationFailure::RequiresMigration)
            );
            assert_eq!(history().await.unwrap(), prefix);
            let started = Instant::now();
            migrate_with(&pool, &through_seats, None).await.unwrap();
            let elapsed = started.elapsed();
            let applied = history().await.unwrap();
            assert_eq!(applied.len(), prefix.len() + 1);
            assert_eq!(&applied[..prefix.len()], prefix);
            assert_eq!(applied.last().unwrap().0, 16);
            assert_eq!(events().await.unwrap(), original);
            let seats: Vec<(String, String, String, String)> = sqlx::query_as(
                "SELECT node_id, pane_id, session_id, placement_event_id FROM azami_delivery_seats",
            )
            .fetch_all(&pool)
            .await
            .unwrap();
            if sample {
                assert_eq!(seats.len(), 1000);
                assert!(seats.iter().all(|(node, pane, session, event)| {
                    let suffix = pane.strip_prefix("pane-").unwrap();
                    node == "current"
                        && session == &format!("session-{suffix}")
                        && event == &format!("rebound-{suffix}")
                }));
                println!(
                    "direct_migration trial={} events=80000 elapsed_ms={}",
                    index + 1,
                    elapsed.as_secs_f64() * 1000.0
                );
            } else {
                assert_eq!(
                    seats,
                    [(
                        "current".into(),
                        "pane".into(),
                        "session".into(),
                        "rebound".into()
                    )]
                );
            }
            assert_eq!(
                migrate_with(&pool, &previous, startup()).await,
                Err(MigrationFailure::IncompatibleGeneration)
            );
            assert_eq!(
                migrate(&pool, startup()).await,
                Err(MigrationFailure::RequiresMigration)
            );
            assert_eq!(history().await.unwrap(), applied);
            migrate_with(&pool, &HISTORICAL_MIGRATIONS, None)
                .await
                .unwrap();
            let latest = history().await.unwrap();
            assert_eq!(&latest[..applied.len()], applied);
            assert_eq!(latest.last().unwrap().0, 20);
            assert_eq!(events().await.unwrap(), original);
            migrate(&pool, startup()).await.unwrap();
        }
    }

    #[tokio::test]
    #[ignore = "requires the disposable PostgreSQL service supplied by CI"]
    async fn postgres_formation_schema_preserves_the_worker_registration_baseline() {
        // Separate schemas still share the database-wide migration and Ledger writer locks.
        let database = crate::PostgresDatabase::create().await.unwrap();
        let url = database.url();
        let options: PgConnectOptions = url.parse().expect("Expected a PostgreSQL URL");
        let setup = super::connect(url).await.unwrap();
        sqlx::raw_sql("CREATE SCHEMA azami_schema_fresh; CREATE SCHEMA azami_schema_upgrade")
            .execute(&setup)
            .await
            .unwrap();

        let fresh = schema_pool(&options, "azami_schema_fresh").await;
        let upgrade = schema_pool(&options, "azami_schema_upgrade").await;
        let startup = || Some(Instant::now() + Duration::from_secs(10));
        let baseline = Migrator {
            migrations: HISTORICAL_MIGRATIONS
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
            migrations: HISTORICAL_MIGRATIONS
                .iter()
                .filter(|migration| migration.version <= 3)
                .cloned()
                .collect::<Vec<_>>()
                .into(),
            ..Migrator::DEFAULT
        };
        migrate(&fresh, startup()).await.unwrap();
        migrate_with(&upgrade, &formation, startup()).await.unwrap();
        assert_eq!(
            migrate(&upgrade, startup()).await,
            Err(MigrationFailure::RequiresMigration)
        );
        let batch_36 = Migrator {
            migrations: HISTORICAL_MIGRATIONS
                .iter()
                .filter(|migration| migration.version <= 10)
                .cloned()
                .collect::<Vec<_>>()
                .into(),
            ..Migrator::DEFAULT
        };
        migrate_with(&upgrade, &batch_36, None).await.unwrap();
        let history = || {
            sqlx::query_as::<_, (i64, Vec<u8>)>(
                "SELECT version, checksum FROM _sqlx_migrations ORDER BY version",
            )
            .fetch_all(&upgrade)
        };
        let mut expected = history().await.unwrap();
        assert_eq!(expected.last().unwrap().0, 10);
        let rebind = HISTORICAL_MIGRATIONS
            .iter()
            .find(|migration| migration.version == 11)
            .unwrap();
        expected.push((11, rebind.checksum.to_vec()));
        let through_rebind = Migrator {
            migrations: HISTORICAL_MIGRATIONS
                .iter()
                .filter(|migration| migration.version <= 11)
                .cloned()
                .collect::<Vec<_>>()
                .into(),
            ..Migrator::DEFAULT
        };
        migrate_with(&upgrade, &through_rebind, startup())
            .await
            .unwrap();
        assert_eq!(history().await.unwrap(), expected);

        assert_eq!(
            migrate(&upgrade, startup()).await,
            Err(MigrationFailure::RequiresMigration)
        );
        assert_eq!(history().await.unwrap(), expected);
        let guides = HISTORICAL_MIGRATIONS
            .iter()
            .find(|migration| migration.version == 12)
            .unwrap();
        expected.push((12, guides.checksum.to_vec()));
        let through_picker = Migrator {
            migrations: HISTORICAL_MIGRATIONS
                .iter()
                .filter(|migration| migration.version <= 12)
                .cloned()
                .collect::<Vec<_>>()
                .into(),
            ..Migrator::DEFAULT
        };
        migrate_with(&upgrade, &through_picker, None).await.unwrap();
        assert_eq!(history().await.unwrap(), expected);

        let continuation = HISTORICAL_MIGRATIONS
            .iter()
            .find(|migration| migration.version == 13)
            .unwrap();
        expected.push((13, continuation.checksum.to_vec()));
        let through_continuation = Migrator {
            migrations: HISTORICAL_MIGRATIONS
                .iter()
                .filter(|migration| migration.version <= 13)
                .cloned()
                .collect::<Vec<_>>()
                .into(),
            ..Migrator::DEFAULT
        };
        migrate_with(&upgrade, &through_continuation, startup())
            .await
            .unwrap();
        assert_eq!(history().await.unwrap(), expected);
        sqlx::query("INSERT INTO azami_worker_registrations (node_id, origin, worker_digest, pairing_expires_at_ms)
                     VALUES ('legacy-node', 'https://legacy.example', $1, 0)")
            .bind(&[37_u8; 32][..]).execute(&upgrade).await.unwrap();
        assert_eq!(
            migrate(&upgrade, startup()).await,
            Err(MigrationFailure::RequiresMigration)
        );
        assert_eq!(history().await.unwrap(), expected);
        let through_enrollment = Migrator {
            migrations: HISTORICAL_MIGRATIONS
                .iter()
                .filter(|migration| migration.version <= 14)
                .cloned()
                .collect::<Vec<_>>()
                .into(),
            ..Migrator::DEFAULT
        };
        migrate_with(&upgrade, &through_enrollment, None)
            .await
            .unwrap();
        let enrollment = HISTORICAL_MIGRATIONS
            .iter()
            .find(|migration| migration.version == 14)
            .unwrap();
        expected.push((14, enrollment.checksum.to_vec()));
        let digests: Vec<Vec<u8>> =
            sqlx::query_scalar("SELECT digest FROM azami_enrollment_digests ORDER BY digest")
                .fetch_all(&upgrade)
                .await
                .unwrap();
        assert_eq!(digests, [vec![7; 32], vec![37; 32]]);
        assert_eq!(history().await.unwrap(), expected);
        let names = HISTORICAL_MIGRATIONS
            .iter()
            .find(|migration| migration.version == 15)
            .unwrap();
        expected.push((15, names.checksum.to_vec()));
        let through_names = Migrator {
            migrations: HISTORICAL_MIGRATIONS
                .iter()
                .filter(|migration| migration.version <= 15)
                .cloned()
                .collect::<Vec<_>>()
                .into(),
            ..Migrator::DEFAULT
        };
        migrate_with(&upgrade, &through_names, startup())
            .await
            .unwrap();
        assert_eq!(history().await.unwrap(), expected);
        assert_eq!(
            migrate(&upgrade, startup()).await,
            Err(MigrationFailure::RequiresMigration)
        );
        migrate(&upgrade, None).await.unwrap();
        let seats = HISTORICAL_MIGRATIONS
            .iter()
            .find(|migration| migration.version == 16)
            .unwrap();
        expected.push((16, seats.checksum.to_vec()));
        expected.extend(
            HISTORICAL_MIGRATIONS
                .iter()
                .filter(|entry| entry.version > 16)
                .map(|entry| (entry.version, entry.checksum.to_vec())),
        );
        assert_eq!(history().await.unwrap(), expected);
        assert_eq!(
            migrate_with(&upgrade, &through_enrollment, startup()).await,
            Err(MigrationFailure::IncompatibleGeneration)
        );
        let name: Option<String> = sqlx::query_scalar(
            "SELECT display_name FROM azami_worker_registrations WHERE node_id = 'legacy-node'",
        )
        .fetch_one(&upgrade)
        .await
        .unwrap();
        assert_eq!(name, None);
        let storage = crate::Storage::from_pool(crate::Pool::Postgres(upgrade.clone()));
        let legacy_node = "legacy-node".to_owned();
        storage
            .set_worker_display_name(
                &legacy_node,
                "https://legacy.example",
                &[37; 32],
                Some("build-box"),
            )
            .await
            .unwrap();
        let names = storage
            .worker_display_names(std::slice::from_ref(&legacy_node))
            .await
            .unwrap();
        assert_eq!(
            names.get(&legacy_node).map(String::as_str),
            Some("build-box")
        );
        storage
            .set_worker_display_name(&legacy_node, "https://legacy.example", &[37; 32], None)
            .await
            .unwrap();
        assert!(
            storage
                .worker_display_names(&[legacy_node])
                .await
                .unwrap()
                .is_empty()
        );

        let allocated: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM azami_active_team_names")
            .fetch_one(&upgrade)
            .await
            .unwrap();
        assert_eq!(allocated, 0);
        let version: i64 = sqlx::query_scalar("SELECT MAX(version) FROM _sqlx_migrations")
            .fetch_one(&upgrade)
            .await
            .unwrap();
        assert_eq!(
            version,
            HISTORICAL_MIGRATIONS.iter().last().unwrap().version
        );
        for pool in [&fresh, &upgrade] {
            let history: Vec<(i64, Vec<u8>)> = sqlx::query_as(
                "SELECT version, checksum FROM _sqlx_migrations
                 WHERE success ORDER BY version",
            )
            .fetch_all(pool)
            .await
            .unwrap();
            let expected: Vec<_> = HISTORICAL_MIGRATIONS
                .iter()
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

        migrate(&upgrade, None).await.unwrap();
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
        assert_eq!(
            migrate_with(&upgrade, &baseline, startup()).await,
            Err(MigrationFailure::IncompatibleGeneration)
        );
    }

    #[tokio::test]
    #[ignore = "requires the disposable PostgreSQL service supplied by CI"]
    async fn postgres_migration_timeouts_do_not_hide_other_sqlstates() {
        let database = crate::PostgresDatabase::create().await.unwrap();
        let url = database.url();
        let pool = super::connect(url).await.unwrap();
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
    async fn postgres_fresh_startup_uses_the_deadline_and_rolls_back_partial_schema() {
        use sqlx::migrate::{Migration, MigrationType};

        let url = super::test_postgres_url("AZAMI_TEST_POSTGRES_URL")
            .expect("The PostgreSQL storage tests need a validated disposable database URL.");
        let options: PgConnectOptions = url.parse().unwrap();
        let mut setup = PgConnection::connect_with(&options).await.unwrap();
        sqlx::query("CREATE DATABASE azami_fresh_startup")
            .execute(&mut setup)
            .await
            .unwrap();
        #[expect(
            clippy::disallowed_methods,
            reason = "The test owns a disposable database."
        )]
        let pool = PgPoolOptions::new()
            .connect_with(options.database("azami_fresh_startup"))
            .await
            .unwrap();
        let mut migrations: Vec<_> = MIGRATIONS.iter().cloned().collect();
        migrations.push(Migration::new(
            997,
            "interrupt fresh initialization".into(),
            MigrationType::Simple,
            sqlx::SqlStr::from_static(
                "CREATE TABLE azami_interrupted (id BIGINT);
                 SELECT pg_sleep(30)",
            ),
            false,
        ));
        let interrupted = Migrator {
            migrations: migrations.into(),
            ..Migrator::DEFAULT
        };
        let mut inspector = pool.acquire().await.unwrap();
        let startup = || Some(Instant::now() + Duration::from_secs(5));
        let migration = migrate_with(&pool, &interrupted, startup());
        tokio::pin!(migration);
        let reached_sql = async {
            loop {
                let sleeping: bool = sqlx::query_scalar(
                    "SELECT EXISTS (SELECT 1 FROM pg_stat_activity
                     WHERE datname = current_database() AND wait_event = 'PgSleep')",
                )
                .fetch_one(&mut *inspector)
                .await
                .unwrap();
                if sleeping {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        };
        tokio::select! {
            result = &mut migration => panic!("startup ended before the last migration's SQL: {result:?}"),
            () = reached_sql => {}
        }
        assert_eq!(migration.await, Err(MigrationFailure::StartupTimeout));

        let objects: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM pg_class WHERE relnamespace = 'public'::regnamespace",
        )
        .fetch_one(&mut *inspector)
        .await
        .unwrap();
        assert_eq!(
            objects, 0,
            "schema, migration history, and metadata roll back"
        );
        drop(inspector);

        migrate(&pool, startup()).await.unwrap();
        let applied: Vec<(i64, Vec<u8>)> = sqlx::query_as(
            "SELECT version, checksum FROM _sqlx_migrations WHERE success ORDER BY version",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        let expected: Vec<_> = MIGRATIONS
            .iter()
            .map(|migration| (migration.version, migration.checksum.to_vec()))
            .collect();
        assert_eq!(applied, expected);
        let generation: i64 =
            sqlx::query_scalar("SELECT minimum_generation FROM azami_ledger_compatibility")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(generation, 1);
        pool.close().await;
        sqlx::query("DROP DATABASE azami_fresh_startup")
            .execute(&mut setup)
            .await
            .unwrap();
    }

    #[tokio::test]
    #[ignore = "requires the disposable PostgreSQL service supplied by CI"]
    async fn postgres_additive_startup_refuses_the_previous_image() {
        let database = crate::PostgresDatabase::create().await.unwrap();
        let url = database.url();
        let pool = super::connect(url).await.unwrap();
        // A competing SQLx migration holds this advisory lock until it finishes.
        let mut blocker = pool.acquire().await.unwrap();
        blocker.lock().await.unwrap();
        let blocked = migrate(&pool, Some(Instant::now() + Duration::from_secs(1))).await;
        blocker.unlock().await.unwrap();
        drop(blocker);
        assert_eq!(blocked, Err(MigrationFailure::StartupTimeout));

        crate::migration_tests::additive_startup_cases!(
            &pool,
            &HISTORICAL_MIGRATIONS,
            migrate_with,
            "BEGIN",
            "LOCK TABLE azami_old IN ACCESS EXCLUSIVE MODE"
        );
        pool.close().await;
    }

    #[tokio::test]
    #[ignore = "requires the disposable PostgreSQL service supplied by CI"]
    async fn postgres_connects_and_migrates() {
        let database = crate::PostgresDatabase::create().await.unwrap();
        let url = database.url();
        let options: PgConnectOptions = url.parse().expect("Expected a PostgreSQL URL");
        let setup = super::connect(url).await.unwrap();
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
