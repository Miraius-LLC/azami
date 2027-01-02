//! Central server for the Formation ledger and its client API.

pub use azami_formation as formation;
pub use azami_storage::ReaderRenewalFailure;
pub use azami_storage::{ConnectionFailure, MigrationRemediation, StorageError};

mod config;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub mod enrollment_admin;
pub mod formation_reads;
mod member_status;
mod metrics;
pub mod observations;
mod run_commands;
pub mod worker_access;
mod workers;
pub use workers::WorkerConnections;

/// Render a Report header from the Team language, Team, Task, author and kind.
pub type ReportHeaderRenderer = fn(&str, &str, &str, &str, formation::ReportKind) -> Option<String>;

pub use config::{
    Config, ListenerConfigError, ListenerInUse, ServerConfigurationError, WindowTaskNoticeRenderer,
};
pub use run_commands::{FormationNoticeCopy, FormationNoticeRenderer, FormationNoticeSeat};

use std::io;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::{
    Router,
    extract::{Request, State},
    http::{StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use axum_server::{Handle, tls_rustls::RustlsConfig};
use azami_application::RunPrincipal;
use azami_core::{Hooks, ServerStarted};
use azami_storage::{
    Backend, LedgerError, LedgerReaderLease, MIGRATION_STARTUP_BUDGET, MigrationMode, Storage,
    code_enrollment::RegistryConfigurationError,
};
use secrecy::{ExposeSecret as _, SecretString};
#[cfg(test)]
use sha2::{Digest as _, Sha256};
use tokio::net::TcpListener;
use tokio::sync::{RwLock, watch};
use tokio::time::{Instant, timeout};
use tracing::Instrument as _;

use config::DEFAULT_DATABASE_URL;

/// Stop a hung test. A correct run finishes long before this. The limit stays below the
/// product's 30-second sweep, which could otherwise stand in for a lost signal.
#[cfg(test)]
const HANG_GUARD: std::time::Duration = std::time::Duration::from_secs(20);

const STARTUP_BUDGET: Duration = Duration::from_secs(10);
const LEDGER_PROBE_BUDGET: Duration = Duration::from_secs(1);
const REQUEST_DRAIN: Duration = Duration::from_secs(2);
const SHUTDOWN_BUDGET: Duration = Duration::from_secs(10);
const REPORT_PURGE_INTERVAL: Duration = Duration::from_secs(60);
const REPORT_PURGE_BUDGET: Duration = Duration::from_secs(2);
const MESSAGE_SWEEP_INTERVAL: Duration = Duration::from_secs(30);

/// The server reached its time budget while registering a ledger reader.
#[derive(Debug, thiserror::Error)]
#[error(
    "Ledger reader registration timed out after {} seconds during {stage}. \
     If the SQLite ledger is busy, wait for the active transaction to finish before retrying.",
    .budget.as_secs()
)]
pub struct LedgerReaderRegistrationTimeout {
    budget: Duration,
    stage: &'static str,
    #[source]
    source: tokio::time::error::Elapsed,
}

impl LedgerReaderRegistrationTimeout {
    /// The registration time budget in seconds.
    pub const fn budget_seconds(&self) -> u64 {
        self.budget.as_secs()
    }

    /// The last registration stage reached before the timeout.
    pub const fn stage(&self) -> &'static str {
        self.stage
    }
}

fn unix_epoch_milliseconds(time: SystemTime) -> Option<i64> {
    let elapsed = time.duration_since(UNIX_EPOCH).ok()?;
    i64::try_from(elapsed.as_millis()).ok()
}

async fn authorize(mut request: Request, next: Next) -> Result<Response, Response> {
    let headers = request.headers();
    let extensions = request.extensions();
    let principal = if request.uri().path()
        == azami_protocol::azami::v1::FORMATION_SERVICE_READ_RUN_STATUS_SPEC.procedure
    {
        workers_for_member(extensions)
            .map_err(member_authorization_response)?
            .authenticate_member(headers, true)
            .await
            .map_err(member_authorization_response)?
    } else {
        match authenticated_principal(headers, extensions).await {
            Ok(principal) => principal,
            Err(workers::MemberAuthFailure::RunEnded)
                if request.uri().path()
                    == azami_protocol::azami::v1::FORMATION_SERVICE_LIST_ASSIGNMENT_REPORTS_SPEC
                        .procedure
                    || request.uri().path()
                        == azami_protocol::azami::v1::FORMATION_SERVICE_READ_INBOX_SPEC
                            .procedure =>
            {
                request
                    .extensions_mut()
                    .insert(formation_reads::EndedMember);
                return Ok(next.run(request).await);
            }
            Err(error) => return Err(member_authorization_response(error)),
        }
    };
    request.extensions_mut().insert(principal);
    Ok(next.run(request).await)
}

fn connect_unary_error(status: StatusCode, error: connectrpc::ConnectError) -> Response {
    (
        status,
        [(header::CONTENT_TYPE, "application/json")],
        error.to_json(),
    )
        .into_response()
}

fn member_authorization_response(error: workers::MemberAuthFailure) -> Response {
    let status = error.status();
    if matches!(error, workers::MemberAuthFailure::RunEnded) {
        connect_unary_error(status, error.rpc_error())
    } else {
        status.into_response()
    }
}

async fn authenticated_principal(
    headers: &axum::http::HeaderMap,
    extensions: &axum::http::Extensions,
) -> Result<RunPrincipal, workers::MemberAuthFailure> {
    workers_for_member(extensions)?
        .authenticate_member(headers, false)
        .await
}

fn workers_for_member(
    extensions: &axum::http::Extensions,
) -> Result<&workers::WorkerTransport, workers::MemberAuthFailure> {
    extensions
        .get::<Arc<workers::WorkerTransport>>()
        .map(Arc::as_ref)
        .ok_or(workers::MemberAuthFailure::Rejected)
}

fn bearer_token(headers: &axum::http::HeaderMap) -> Option<&str> {
    let value = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())?;
    let (scheme, token) = value.split_once(' ')?;
    (scheme.eq_ignore_ascii_case("bearer") && !token.is_empty()).then_some(token)
}

fn api() -> Router {
    authenticated_api(
        Router::new()
            .route(
                "/azami.v1.FormationService/ListMemberPanes",
                post(retired_formation_rpc),
            )
            .fallback(|| async { StatusCode::SERVICE_UNAVAILABLE }),
    )
}

async fn retired_formation_rpc() -> Response {
    connect_unary_error(
        StatusCode::NOT_IMPLEMENTED,
        connectrpc::ConnectError::unimplemented("This standalone Formation RPC has been retired"),
    )
}

fn authenticated_api(router: Router) -> Router {
    router.layer(middleware::from_fn(authorize))
}

#[derive(Clone)]
struct ApiAdmission {
    reader: Arc<LedgerReaderLease>,
    phase: watch::Receiver<ServerPhase>,
    active: Arc<RwLock<()>>,
}

impl ApiAdmission {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn is_ready(&self) -> bool {
        *self.phase.borrow() == ServerPhase::Ready && self.reader.is_current()
    }
}

#[derive(Clone, Default)]
struct AdmittedRequest {
    _active: Option<Arc<tokio::sync::OwnedRwLockReadGuard<()>>>,
    _slot: Option<Arc<tokio::sync::OwnedSemaphorePermit>>,
}

fn hold_delivery_slot(
    context: connectrpc::RequestContext,
    slot: Option<Arc<tokio::sync::OwnedSemaphorePermit>>,
) -> connectrpc::RequestContext {
    let mut extensions = context.extensions().clone();
    let mut admission = extensions.remove::<AdmittedRequest>().unwrap_or_default();
    admission._slot = slot;
    extensions.insert(admission);
    context.with_extensions(extensions)
}

fn api_router(
    workers: Arc<workers::WorkerTransport>,
    tls: bool,
    admission: ApiAdmission,
) -> Router {
    if workers.enrollment_recovery_required {
        return Router::new();
    }
    let lifecycle = Arc::clone(&workers.lifecycle);
    let reads = authenticated_api(formation_reads::router_with_connections(
        Arc::clone(&lifecycle),
        Arc::clone(&workers.connections),
    ));
    workers::with_request_origin(api().merge(reads), tls)
        .merge(Arc::clone(&workers).router(tls))
        .merge(workers::with_request_origin(
            run_commands::router(
                Arc::clone(&lifecycle),
                Arc::clone(&workers.connections),
                workers.formation_notice_renderer,
            ),
            tls,
        ))
        .layer(middleware::from_fn_with_state(admission, admit_api))
        .layer(axum::Extension(lifecycle))
        .layer(axum::Extension(workers))
}

fn api_unavailable() -> Response {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        axum::Json(serde_json::json!({
            "code": "unavailable",
            "message": azami_protocol::LEDGER_READER_UNAVAILABLE,
        })),
    )
        .into_response()
}

async fn admit_api(
    State(admission): State<ApiAdmission>,
    mut request: Request,
    next: Next,
) -> Response {
    use azami_protocol::azami::v1 as wire;

    let procedure = request.uri().path();
    // These handlers still authenticate the Worker and verify its generation.
    let worker_maintenance = [
        wire::WORKER_SERVICE_WORKER_HEARTBEAT_SPEC.procedure,
        wire::WORKER_SERVICE_REPORT_OBSERVATIONS_SPEC.procedure,
        wire::WORKER_SERVICE_RECORD_DELIVERY_RECEIPT_SPEC.procedure,
        wire::WORKER_SERVICE_REPORT_DELIVERY_DEFERRAL_SPEC.procedure,
        wire::WORKER_SERVICE_REPORT_DELIVERY_RECOVERY_SPEC.procedure,
    ]
    .contains(&procedure);
    let admitted = if worker_maintenance {
        None
    } else {
        let Ok(guard) = admission.active.try_read_owned() else {
            return api_unavailable();
        };
        Some(AdmittedRequest {
            _active: Some(Arc::new(guard)),
            _slot: None,
        })
    };
    let phase = *admission.phase.borrow();
    if !admission.reader.is_current()
        || !(phase == ServerPhase::Ready || phase == ServerPhase::Quiescing && worker_maintenance)
    {
        return api_unavailable();
    }
    let command_entry = [
        wire::HANDSHAKE_SERVICE_HANDSHAKE_SPEC.procedure,
        wire::WORKER_SERVICE_DISCOVER_MEMBER_SEATS_SPEC.procedure,
        wire::WORKER_SERVICE_PREPARE_MEMBER_CREDENTIAL_SPEC.procedure,
        wire::WORKER_SERVICE_EXCHANGE_MEMBER_CREDENTIAL_SPEC.procedure,
        wire::WORKER_SERVICE_PREPARE_FORMATION_ENTRY_SPEC.procedure,
    ]
    .contains(&procedure);
    let span = tracing::trace_span!(
        "ledger_api",
        command_entry,
        worker_heartbeat = procedure == wire::WORKER_SERVICE_WORKER_HEARTBEAT_SPEC.procedure
    );
    if let Some(active) = &admitted {
        request.extensions_mut().insert(active.clone());
    }
    next.run(request).instrument(span).await
}

fn quiesce_api<'a>(
    phase: &'a watch::Sender<ServerPhase>,
    active: &'a RwLock<()>,
    deadline: Instant,
    api: impl Future<Output = io::Result<()>> + 'a,
    probe: impl Future<Output = io::Result<()>> + 'a,
) -> impl Future<Output = Option<io::Result<()>>> + 'a {
    phase.send_replace(ServerPhase::Quiescing);
    async move {
        tokio::select! {
            _ = tokio::time::timeout_at(deadline, active.write()) => {},
            result = api => return Some(result),
            result = probe => return Some(result),
        }
        phase.send_replace(ServerPhase::Draining);
        None
    }
}

async fn renew_ledger_reader(reader: &LedgerReaderLease) -> io::Result<()> {
    loop {
        tokio::time::sleep(reader.renewal_interval()).await;
        let started = Instant::now();
        if let Err(failure) = reader.renew_with_retry().await {
            tracing::error!(
                event = "ledger_reader_renewal_failed",
                code = failure.code(),
                reason = failure.error.code(),
                stage = failure.stage.code(),
                elapsed_ms = failure.elapsed.as_secs_f64() * 1_000.0,
                budget_ms = failure.budget.map(|budget| budget.as_secs_f64() * 1_000.0),
                transaction_error = failure.transaction_error,
                next_action = failure.next_action(),
                "Ledger reader renewal failed; stopping server"
            );
            return Err(io::Error::other(failure));
        }
        tracing::debug!(
            backend = ?reader.backend(),
            elapsed_ms = started.elapsed().as_secs_f64() * 1_000.0,
            outcome = "renewed",
            "Ledger reader renewal"
        );
    }
}

async fn purge_expired_reports(storage: &Storage, workers: &workers::WorkerTransport) -> ! {
    loop {
        tokio::time::sleep(REPORT_PURGE_INTERVAL).await;
        let purge = storage.purge_expired_report_bodies_dispatching(|senders| {
            for sender in senders {
                workers.wake_direct(sender);
            }
        });
        match timeout(REPORT_PURGE_BUDGET, purge).await {
            Ok(Ok(0)) => {}
            Ok(Ok(deleted)) => tracing::debug!(deleted, "Expired report bodies deleted"),
            Ok(Err(error)) => tracing::warn!(%error, "Could not delete expired report bodies"),
            Err(_) => tracing::warn!("Expired report body cleanup reached its deadline"),
        }
    }
}

pub(crate) async fn run_delivery_write<T: Send + 'static>(
    write: impl Future<Output = Result<T, connectrpc::ConnectError>> + Send + 'static,
) -> Result<T, connectrpc::ConnectError> {
    use tracing::Instrument as _;

    // Dropping the response future drops only the join handle, not the work.
    tokio::spawn(write.in_current_span())
        .await
        .map_err(|error| {
            tracing::error!(%error, "Delivery write task did not complete");
            connectrpc::ConnectError::internal("delivery_write_interrupted")
        })?
}

#[cfg(test)]
#[tokio::test]
async fn disconnect_does_not_cancel_a_delivery_write_between_commit_and_wake() {
    let (committed, confirmed) = tokio::sync::oneshot::channel();
    let (release, paused) = tokio::sync::oneshot::channel();
    let (wake, delivered) = tokio::sync::oneshot::channel();
    let request = tokio::spawn(run_delivery_write(async move {
        committed.send(()).unwrap();
        paused.await.unwrap();
        wake.send(()).unwrap();
        Ok(())
    }));
    confirmed.await.unwrap();
    request.abort();
    assert!(request.await.unwrap_err().is_cancelled());
    release
        .send(())
        .expect("the committed write still owns its wake");
    delivered.await.unwrap();
}

async fn sweep_expired_messages(storage: &Storage, workers: &workers::WorkerTransport) -> ! {
    let mut interval = tokio::time::interval(MESSAGE_SWEEP_INTERVAL);
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut input_expiries = workers::InputExpirySweep::default();
    let mut socket_checks = tokio::time::interval(Duration::from_secs(5));
    socket_checks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut socket_cursor = Default::default();
    loop {
        tokio::select! {
            _ = interval.tick() => {}
            _ = socket_checks.tick() => {
                if let Ok(Err(error)) = timeout(REPORT_PURGE_BUDGET, workers.sweep_socket_starts(&mut socket_cursor)).await {
                    tracing::warn!(%error, "Could not check socket handoffs");
                }
                continue;
            }
        }
        let sweep = storage.sweep_messages_dispatching(|senders| {
            for sender in senders {
                workers.wake_direct(sender);
            }
        });
        match timeout(REPORT_PURGE_BUDGET, sweep).await {
            Ok(Ok((sealed, deleted))) => {
                if sealed != 0 || deleted != 0 {
                    tracing::debug!(sealed, deleted, "Expired Messages swept");
                }
            }
            Ok(Err(error)) => tracing::warn!(%error, "Could not sweep expired Messages"),
            Err(_) => tracing::warn!(
                "Message cleanup reached its deadline; completed expiry stays committed"
            ),
        }
        if timeout(
            REPORT_PURGE_BUDGET,
            workers.sweep_disconnected_messages(Instant::now()),
        )
        .await
        .is_err()
        {
            tracing::warn!("Disconnected Message confirmation sweep reached its deadline");
        }
        if timeout(
            REPORT_PURGE_BUDGET,
            input_expiries.sweep(workers, Instant::now()),
        )
        .await
        .is_err()
        {
            tracing::warn!("Delivery input settlement reached its deadline");
        }
    }
}

const READINESS_PHASE_HEADER: &str = "azami-readiness";
const READINESS_REASON_HEADER: &str = "azami-readiness-reason";
const STARTING_PHASE: &str = "starting";

#[derive(Clone, Copy, PartialEq, Eq)]
enum ServerPhase {
    Starting,
    Ready,
    Quiescing,
    Draining,
}

fn ledger_probes(
    phase: watch::Receiver<ServerPhase>,
    ledger: Arc<OnceLock<(Arc<Storage>, Arc<LedgerReaderLease>)>>,
) -> Router {
    let health_reader = Arc::clone(&ledger);
    probes(
        phase,
        move || {
            let ledger = Arc::clone(&ledger);
            async move {
                match ledger.get() {
                    Some((storage, _)) => storage.is_reachable().await,
                    None => false,
                }
            }
        },
        move || {
            health_reader
                .get()
                .is_some_and(|(_, reader)| reader.is_current())
        },
    )
}

fn probes<F, Fut>(
    phase: watch::Receiver<ServerPhase>,
    ledger_reachable: F,
    reader_is_current: impl Fn() -> bool + Clone + Send + Sync + 'static,
) -> Router
where
    F: Fn() -> Fut + Clone + Send + Sync + 'static,
    Fut: Future<Output = bool> + Send + 'static,
{
    let metrics = Arc::new(metrics::Metrics::new());
    let ledger_metrics = Arc::clone(&metrics);
    let probes = Router::new()
        .route("/livez", get(|| async { StatusCode::OK }))
        .route(
            "/readyz",
            get(
                move |State(phase): State<watch::Receiver<ServerPhase>>| async move {
                    let unavailable = |reason: ReadinessReason| {
                        (
                            StatusCode::SERVICE_UNAVAILABLE,
                            [(READINESS_REASON_HEADER, reason.code())],
                        )
                            .into_response()
                    };
                    let unavailable_reason = || {
                        if !reader_is_current() {
                            Some(ReadinessReason::LeaseExpired)
                        } else if matches!(
                            *phase.borrow(),
                            ServerPhase::Quiescing | ServerPhase::Draining
                        ) {
                            Some(ReadinessReason::Draining)
                        } else {
                            None
                        }
                    };
                    if *phase.borrow() == ServerPhase::Starting {
                        return (
                            StatusCode::SERVICE_UNAVAILABLE,
                            [(READINESS_PHASE_HEADER, STARTING_PHASE)],
                        )
                            .into_response();
                    }
                    if let Some(reason) = unavailable_reason() {
                        return unavailable(reason);
                    }
                    let reachable = timeout(LEDGER_PROBE_BUDGET, ledger_reachable()).await;
                    ledger_metrics.record_ledger_check(matches!(reachable, Ok(true)));
                    if let Some(reason) = unavailable_reason() {
                        return unavailable(reason);
                    }
                    match reachable {
                        Ok(true) => StatusCode::OK.into_response(),
                        Ok(false) => unavailable(ReadinessReason::ProbeFailed),
                        Err(_) => unavailable(ReadinessReason::ProbeTimeout),
                    }
                },
            ),
        )
        .with_state(phase);
    metrics::with_metrics(probes, metrics)
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

/// The states explicitly reported by a successful readiness exchange.
pub enum ReadinessStatus {
    Ready,
    Starting,
}

/// An allowlisted reason reported by the loopback readiness listener.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadinessReason {
    LeaseExpired,
    ProbeTimeout,
    ProbeFailed,
    Draining,
}

impl ReadinessReason {
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::LeaseExpired => "ledger_reader_lease_expired",
            Self::ProbeTimeout => "ledger_probe_timeout",
            Self::ProbeFailed => "ledger_probe_failed",
            Self::Draining => "draining",
        }
    }

    fn from_header(header: &axum::http::HeaderValue) -> Option<Self> {
        [
            Self::LeaseExpired,
            Self::ProbeTimeout,
            Self::ProbeFailed,
            Self::Draining,
        ]
        .into_iter()
        .find(|reason| header == reason.code())
    }
}

/// Transport failures while probing the local readiness listener.
#[derive(Debug, thiserror::Error)]
pub enum ReadinessTransportError {
    #[error("the readiness probe exceeded its {0:?} deadline")]
    TimedOut(Duration),
    #[error(transparent)]
    Connect(#[from] io::Error),
    #[error(transparent)]
    Http(#[from] hyper::Error),
}

/// Failures while probing the server's local readiness endpoint.
#[derive(Debug, thiserror::Error)]
pub enum ReadinessError {
    #[error("The readiness listener is unavailable")]
    Transport(#[from] ReadinessTransportError),
    #[error("The server is not ready")]
    UnexpectedStatus(StatusCode),
    #[error("The server is not ready ({})", .0.code())]
    Reported(ReadinessReason),
}

const READINESS_PROBE_BUDGET: Duration = Duration::from_secs(2);

/// Check readiness through the same effective loopback endpoint as the service.
pub async fn check_ready(config: &Config) -> Result<ReadinessStatus, ReadinessError> {
    probe_readiness(config.health_address(), READINESS_PROBE_BUDGET).await
}

/// Tell a Server that answers readiness checks from any other program.
async fn health_port_in_use(config: &Config) -> ListenerInUse {
    let port = config.health_address().port();
    match check_ready(config).await {
        Ok(_) | Err(ReadinessError::Reported(_)) => ListenerInUse::AnotherServer(port),
        Err(ReadinessError::Transport(_) | ReadinessError::UnexpectedStatus(_)) => {
            ListenerInUse::Health(port)
        }
    }
}

async fn probe_readiness(
    address: SocketAddr,
    budget: Duration,
) -> Result<ReadinessStatus, ReadinessError> {
    let response = timeout(budget, async {
        let stream = tokio::net::TcpStream::connect(address).await?;
        let (mut sender, connection) =
            hyper::client::conn::http1::handshake(hyper_util::rt::TokioIo::new(stream)).await?;
        let driver = tokio::spawn(connection);
        let mut request = axum::http::Request::new(axum::body::Body::empty());
        *request.uri_mut() = axum::http::Uri::from_static("/readyz");
        if let Ok(host) = axum::http::HeaderValue::from_str(&address.to_string()) {
            request.headers_mut().insert(header::HOST, host);
        }
        request.headers_mut().insert(
            header::CONNECTION,
            axum::http::HeaderValue::from_static("close"),
        );
        let response = sender.send_request(request).await;
        drop(sender);
        driver.abort();
        Ok::<_, ReadinessTransportError>(response?)
    })
    .await
    .map_err(|_| ReadinessTransportError::TimedOut(budget))??;
    match response.status() {
        StatusCode::OK => Ok(ReadinessStatus::Ready),
        StatusCode::SERVICE_UNAVAILABLE
            if response
                .headers()
                .get(READINESS_PHASE_HEADER)
                .is_some_and(|phase| phase == STARTING_PHASE) =>
        {
            Ok(ReadinessStatus::Starting)
        }
        StatusCode::SERVICE_UNAVAILABLE => Err(response
            .headers()
            .get(READINESS_REASON_HEADER)
            .and_then(ReadinessReason::from_header)
            .map_or(
                ReadinessError::UnexpectedStatus(StatusCode::SERVICE_UNAVAILABLE),
                ReadinessError::Reported,
            )),
        status => Err(ReadinessError::UnexpectedStatus(status)),
    }
}

fn database_url(config: &mut Config, remote: bool) -> io::Result<SecretString> {
    let configured = config.database_url.take();
    if config.require_postgres {
        return configured
            .filter(|url| Backend::from_url(url.expose_secret()) == Ok(Backend::Postgres))
            .ok_or_else(|| {
                invalid("Configure a PostgreSQL database URL for the reference container")
            });
    }

    configured
        .or_else(|| (!remote).then(|| SecretString::from(DEFAULT_DATABASE_URL)))
        .ok_or_else(|| invalid("Configure the database URL for this deployment"))
}

async fn migrate_at_startup(database_url: SecretString) -> io::Result<Storage> {
    Storage::open_ledger(
        database_url.expose_secret(),
        MigrationMode::Startup {
            budget: MIGRATION_STARTUP_BUDGET,
        },
    )
    .await
    .map_err(io::Error::other)
}

/// Validate the startup configuration without binding or opening the Ledger.
pub async fn check_config(mut config: Config) -> io::Result<()> {
    let (addresses, _) = startup_configuration(&mut config).await?;
    let remote = addresses.iter().any(|address| !address.ip().is_loopback());
    let database_url = database_url(&mut config, remote)?;
    Storage::check_connection_settings(database_url.expose_secret())
        .await
        .map_err(io::Error::other)
}

async fn startup_configuration(
    config: &mut Config,
) -> io::Result<(Vec<SocketAddr>, Option<RustlsConfig>)> {
    use config::ConfigurationIssue as Issue;

    let addresses = config.api_addresses().await;
    if addresses
        .as_ref()
        .is_ok_and(|addresses| addresses.iter().any(|address| !address.ip().is_loopback()))
    {
        if config.tls.is_none() && !config.issues.contains(&Issue::TlsPair) {
            config.issues.push(Issue::TlsPair);
        }
        if !config.enrollment_configured {
            config.issues.extend([
                Issue::EnrollmentDirectory,
                Issue::EnrollmentOrigin,
                Issue::EnrollmentBootstrap,
            ]);
        }
    }
    if config.enrollment_configured && config.deployment_file().is_none() {
        config.issues.push(Issue::EnrollmentDeployment);
    }
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    if let Some(directory) = &config.enrollment_runtime_directory
        && enrollment_admin::verify_directory(directory, nix::unistd::geteuid().as_raw()).is_err()
    {
        config.issues.push(Issue::EnrollmentDirectory);
    }
    // Retain the listener diagnostic when it is the only configuration problem.
    if config.issues.is_empty()
        && addresses.as_ref().is_ok_and(|addresses| {
            addresses
                .iter()
                .any(|address| address.port() == config.health_address().port())
        })
    {
        return Err(ListenerConfigError::PortConflict(config.health_address().port()).into());
    }
    let tls = match &config.tls {
        Some((cert, key)) => match RustlsConfig::from_pem_file(cert, key).await {
            Ok(tls) => Some(tls),
            Err(_) => {
                config.issues.push(Issue::TlsFiles);
                None
            }
        },
        None => None,
    };
    config.reject_configuration_issues()?;
    Ok((addresses?, tls))
}

/// Serve the API and loopback health probes until SIGTERM or Ctrl-C.
pub async fn serve(config: Config, hooks: &Hooks) -> io::Result<()> {
    serve_inner(config, hooks, None, ProcessControl::Disabled)
        .await
        .map(|_| ())
}

/// A process control request sent over the local administration socket.
#[derive(Clone, Copy, Debug, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProcessAction {
    Stop,
    Restart,
}

/// The action the foreground CLI applies after the running Server drains.
#[derive(Debug)]
pub enum ProcessExit {
    Stop,
    Restart(PathBuf),
}

enum ProcessControl {
    Disabled,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    Foreground(Option<PathBuf>),
}

/// Serve the foreground CLI with the executable path captured at startup.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub async fn serve_with_process_control(
    config: Config,
    hooks: &Hooks,
    executable: Option<PathBuf>,
) -> io::Result<ProcessExit> {
    serve_inner(config, hooks, None, ProcessControl::Foreground(executable)).await
}

/// Serve using already bound API and health listeners.
///
/// Both listener addresses must match the configured addresses.
pub async fn serve_with_listeners(
    config: Config,
    hooks: &Hooks,
    api_listener: TcpListener,
    health_listener: TcpListener,
) -> io::Result<()> {
    serve_inner(
        config,
        hooks,
        Some((api_listener, health_listener)),
        ProcessControl::Disabled,
    )
    .await
    .map(|_| ())
}

async fn serve_inner(
    mut config: Config,
    hooks: &Hooks,
    listeners: Option<(TcpListener, TcpListener)>,
    process_control: ProcessControl,
) -> io::Result<ProcessExit> {
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    let _ = process_control;
    let (addresses, tls) = startup_configuration(&mut config).await?;
    let health_address = config.health_address();
    let remote = addresses.iter().any(|address| !address.ip().is_loopback());
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    let admin = config
        .enrollment_admin
        .as_ref()
        .map(|_| enrollment_admin::Endpoint::bind(&config))
        .transpose()
        .map_err(io::Error::other)?;
    let database_url = database_url(&mut config, remote)?;
    let enrollment_code_key = config.startup_enrollment_code_key()?;

    #[cfg(unix)]
    let mut sigterm = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    let signal = async {
        #[cfg(unix)]
        tokio::select! {
            _ = sigterm.recv() => Ok(()),
            result = tokio::signal::ctrl_c() => result,
        }
        #[cfg(not(unix))]
        tokio::signal::ctrl_c().await
    };

    let (api_listener, probe_listener) = match listeners {
        Some((api, health)) => {
            if !addresses.contains(&api.local_addr()?) || health.local_addr()? != health_address {
                return Err(invalid(
                    "Bound listeners must match the configured addresses",
                ));
            }
            (Some(api), health)
        }
        None => match TcpListener::bind(health_address).await {
            Ok(health) => (None, health),
            Err(error) if error.kind() == io::ErrorKind::AddrInUse => {
                return Err(health_port_in_use(&config).await.into());
            }
            Err(error) => return Err(error),
        },
    };
    let probe_handle: Handle<SocketAddr> = Handle::new();
    let (phase, probe_phase) = watch::channel(ServerPhase::Starting);
    let ledger = Arc::new(OnceLock::new());
    let probe_router = ledger_probes(probe_phase, Arc::clone(&ledger));
    let probe_server = axum_server::from_tcp(probe_listener.into_std()?)?
        .handle(probe_handle.clone())
        .serve(probe_router.into_make_service());

    tracing::info!(%health_address, "Waiting for ledger migrations");
    tokio::pin!(probe_server, signal);
    let storage = tokio::select! {
        result = &mut probe_server => return result.map(|_| ProcessExit::Stop),
        result = &mut signal => return result.map(|_| ProcessExit::Stop),
        result = migrate_at_startup(database_url) => result?,
    };
    let startup = async {
        storage
            .configure_enrollment_registry(
                config.enrollment_authority().as_ref(),
                enrollment_code_key.as_ref(),
                config.enrollment_recovery_required,
            )
            .await
            .map_err(|error| match error {
                RegistryConfigurationError::Refused(refusal) => {
                    io::Error::new(io::ErrorKind::InvalidInput, refusal)
                }
                RegistryConfigurationError::Ledger(error) => io::Error::other(error),
            })?;
        let storage = Arc::new(storage);
        let listener = match api_listener {
            Some(listener) => listener,
            None => TcpListener::bind(&addresses[..]).await.map_err(|error| {
                match addresses.first() {
                    Some(address) if error.kind() == io::ErrorKind::AddrInUse => {
                        ListenerInUse::Api(address.port()).into()
                    }
                    _ => error,
                }
            })?,
        };
        tracing::info!("Registering the ledger reader");
        let mut registration_stage = "starting";
        let reader = timeout(STARTUP_BUDGET, async {
            #[cfg(test)]
            tests::pause_registration().await;
            storage
                .register_ledger_reader_with_progress(|stage| {
                    registration_stage = stage;
                    tracing::debug!(stage, "Ledger reader registration progress");
                })
                .await
        })
        .await
        .map_err(|source| {
            io::Error::new(
                io::ErrorKind::TimedOut,
                LedgerReaderRegistrationTimeout {
                    budget: STARTUP_BUDGET,
                    stage: registration_stage,
                    source,
                },
            )
        })?
        .map(Arc::new)
        .map_err(io::Error::other)?;
        Ok::<_, io::Error>((storage, listener, reader))
    };
    // A shutdown signal stays pending until the registered reader can drain.
    let (storage, listener, reader) = tokio::select! {
        result = &mut probe_server => return result.map(|_| ProcessExit::Stop),
        result = startup => result?,
    };
    let listen = listener.local_addr()?;
    let api_handle: Handle<SocketAddr> = Handle::new();
    let api_handle_for_server = api_handle.clone();
    let listener = listener.into_std()?;
    ledger.get_or_init(|| (Arc::clone(&storage), Arc::clone(&reader)));
    let workers = Arc::new(
        workers::WorkerTransport::new(
            Arc::clone(&storage),
            config.worker_lease_timeout(),
            config.credential_lifetimes(),
        )
        .with_code_enrollment(enrollment_code_key, config.enrollment_recovery_required)
        .with_local_enrollment_authority(config.enrollment_admin.as_ref())
        .with_delivery_input_timing(config.delivery_input_timing)
        .with_formation_entry_capacity(config.formation_entry_capacity)
        .with_formation_notice_renderer(config.formation_notice_renderer)
        .with_report_header(config.report_header)
        .with_window_task_notice_renderer(config.window_task_notice_renderer)
        .with_server_phase(phase.subscribe()),
    );
    let active_api = Arc::new(RwLock::new(()));
    let admission = ApiAdmission {
        reader: Arc::clone(&reader),
        phase: phase.subscribe(),
        active: Arc::clone(&active_api),
    };
    let api_service = api_router(Arc::clone(&workers), tls.is_some(), admission.clone())
        .into_make_service_with_connect_info::<SocketAddr>();
    let api_server = async move {
        match tls {
            Some(tls) => {
                axum_server::from_tcp_rustls(listener, tls)?
                    .map(|acceptor| acceptor.acceptor(axum_server::accept::NoDelayAcceptor::new()))
                    .handle(api_handle_for_server)
                    .serve(api_service)
                    .await
            }
            None => {
                axum_server::from_tcp(listener)?
                    .handle(api_handle_for_server)
                    .serve(api_service)
                    .await
            }
        }
    };
    if !reader.is_current() {
        return Err(io::Error::other(LedgerError::ReaderLeaseExpired));
    }
    let admin_server = async {
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        if let Some((endpoint, config)) = admin.as_ref().zip(config.enrollment_admin.as_ref()) {
            return endpoint
                .serve(
                    config,
                    enrollment_code_key,
                    &storage,
                    &workers,
                    &admission,
                    &process_control,
                )
                .await;
        }
        std::future::pending::<io::Result<ProcessExit>>().await
    };
    tokio::pin!(admin_server);
    phase.send_replace(ServerPhase::Ready);
    tracing::info!(%listen, %health_address, "Server listening");
    hooks.server_started.run(&ServerStarted {
        listen: listen.to_string(),
    });

    let (signal_result, drained, drain_started, process_action) = {
        let renew_reader = renew_ledger_reader(&reader);
        tokio::pin!(api_server, renew_reader);
        let (signal_result, renewal_stopped, process_action) = {
            let purge_reports = purge_expired_reports(&storage, &workers);
            let sweep_messages = sweep_expired_messages(&storage, &workers);
            tokio::pin!(purge_reports, sweep_messages);
            tokio::select! {
                result = &mut api_server => return result.map(|_| ProcessExit::Stop),
                result = &mut admin_server => (Ok(()), false, Some(result?)),
                result = &mut probe_server => return result.map(|_| ProcessExit::Stop),
                result = &mut signal => (result, false, None),
                result = &mut renew_reader => (result, true, None),
                never = &mut purge_reports => match never {},
                never = &mut sweep_messages => match never {},
            }
        };

        let drain_started = Instant::now();
        let deadline = drain_started + REQUEST_DRAIN;
        tracing::info!(
            event = "server_drain_started",
            api_connections = api_handle.connection_count(),
            health_connections = probe_handle.connection_count(),
            grace_ms = REQUEST_DRAIN.as_millis(),
            "Server draining"
        );
        let drain = timeout(SHUTDOWN_BUDGET, async {
            let quiesced = quiesce_api(
                &phase,
                &active_api,
                deadline,
                &mut api_server,
                &mut probe_server,
            );
            // Keep accepting connections while the outer gate rejects new
            // commands. Already admitted unary handlers keep their Worker.
            if let Some(result) = quiesced.await {
                return result;
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            api_handle.graceful_shutdown(Some(remaining));
            probe_handle.graceful_shutdown(Some(remaining));
            let timed = |listener, result: io::Result<()>| {
                tracing::info!(
                    event = "server_listener_drained",
                    listener,
                    elapsed_ms = drain_started.elapsed().as_millis(),
                    "Server listener drained"
                );
                result
            };
            tokio::try_join!(async { timed("api", api_server.await) }, async {
                timed("health", probe_server.await)
            },)
            .map(|_| ())
        });
        let drained = tokio::select! {
            result = drain => result,
            result = &mut admin_server, if process_action.is_none() => return result,
            result = &mut renew_reader, if !renewal_stopped => return result.map(|_| ProcessExit::Stop),
        };
        (signal_result, drained, drain_started, process_action)
    }; // Drop any in-flight renewal before retiring the reader.
    let cleanup = async {
        match drained {
            Ok(result) => {
                result?;
                let retirement_started = Instant::now();
                timeout(LEDGER_PROBE_BUDGET, reader.retire())
                    .await
                    .map_err(io::Error::other)?
                    .map_err(io::Error::other)?;
                tracing::info!(
                    event = "server_reader_retired",
                    elapsed_ms = drain_started.elapsed().as_millis(),
                    retirement_ms = retirement_started.elapsed().as_millis(),
                    "Ledger reader retired"
                );
            }
            Err(_) => tracing::warn!("Shutdown deadline reached"),
        }
        Ok(())
    }
    .await;
    shutdown_result(signal_result, cleanup).map(|_| process_action.unwrap_or(ProcessExit::Stop))
}

fn shutdown_result(initiating: io::Result<()>, cleanup: io::Result<()>) -> io::Result<()> {
    if let Err(error) = initiating {
        if let Err(cleanup_error) = cleanup {
            tracing::warn!(event = "server_shutdown_cleanup_failed", %cleanup_error,
                "Server shutdown cleanup failed");
        }
        return Err(error);
    }
    cleanup
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[test]
    fn shutdown_keeps_the_initiating_error_through_failed_cleanup() {
        let result = shutdown_result(
            Err(io::Error::other("renewal failed")),
            Err(io::Error::other("retirement failed")),
        );
        assert_eq!(result.unwrap_err().to_string(), "renewal failed");
        assert!(shutdown_result(Ok(()), Ok(())).is_ok());
        assert!(shutdown_result(Ok(()), Err(io::Error::other("retirement failed"))).is_err());
    }

    #[tokio::test]
    async fn ledger_reader_timeout_explains_the_wait_and_retry_condition() {
        let source = timeout(Duration::ZERO, std::future::pending::<()>())
            .await
            .unwrap_err();
        let error = LedgerReaderRegistrationTimeout {
            budget: STARTUP_BUDGET,
            stage: "commit",
            source,
        };
        let diagnostic = error.to_string();
        assert!(diagnostic.contains("after 10 seconds during commit"));
        assert!(diagnostic.contains("wait for the active transaction to finish"));
    }

    #[test]
    fn unix_epoch_milliseconds_truncates_submilliseconds_and_rejects_out_of_range_values() {
        assert_eq!(unix_epoch_milliseconds(UNIX_EPOCH), Some(0));
        assert_eq!(
            unix_epoch_milliseconds(UNIX_EPOCH + Duration::from_micros(12_345)),
            Some(12)
        );
        assert_eq!(
            unix_epoch_milliseconds(UNIX_EPOCH - Duration::from_millis(1)),
            None
        );

        let max_millis = Duration::from_millis(i64::MAX.cast_unsigned());
        if let Some(overflow) = UNIX_EPOCH.checked_add(max_millis + Duration::from_millis(1)) {
            assert_eq!(
                unix_epoch_milliseconds(overflow - Duration::from_millis(1)),
                Some(i64::MAX)
            );
            assert_eq!(unix_epoch_milliseconds(overflow), None);
        }
    }

    type RegistrationPause = (
        tokio::sync::oneshot::Sender<()>,
        tokio::sync::oneshot::Receiver<()>,
    );

    tokio::task_local! {
        static REGISTRATION_PAUSE: std::cell::RefCell<Option<RegistrationPause>>;
    }

    pub(super) async fn pause_registration() {
        let pause = REGISTRATION_PAUSE
            .try_with(|pause| pause.borrow_mut().take())
            .ok()
            .flatten();
        if let Some((entered, resume)) = pause {
            entered.send(()).unwrap();
            resume.await.unwrap();
        }
    }

    // A process signal reaches every Server in this test binary.
    static PAUSED_SERVERS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    struct PausedServer {
        health: String,
        resume: tokio::sync::oneshot::Sender<()>,
        started: Arc<AtomicBool>,
        task: tokio::task::JoinHandle<io::Result<ProcessExit>>,
        _database: azami_storage::test_fixtures::SqliteFixture,
        _serial: tokio::sync::MutexGuard<'static, ()>,
    }

    /// Start a Server and hold it inside the budgeted reader registration.
    async fn server_paused_at_registration() -> PausedServer {
        let serial = PAUSED_SERVERS.lock().await;
        let database = azami_storage::test_fixtures::SqliteFixture::new()
            .await
            .unwrap();
        let api = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let health = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let health_address = health.local_addr().unwrap();
        let config = Config::resolve(
            azami_config::ServerFileConfig {
                listen: Some(api.local_addr().unwrap().to_string()),
                health_port: Some(health_address.port()),
                database_url: Some(database.url().to_owned()),
                ..Default::default()
            },
            None,
            None,
            |_| Ok(None),
        )
        .unwrap();
        let started = Arc::new(AtomicBool::new(false));
        let mut hooks = Hooks::default();
        let marker = Arc::clone(&started);
        hooks
            .server_started
            .add(0, Box::new(move |_| marker.store(true, Ordering::SeqCst)));
        let (entered, paused) = tokio::sync::oneshot::channel();
        let (resume, resumed) = tokio::sync::oneshot::channel();
        let task = tokio::spawn(REGISTRATION_PAUSE.scope(
            std::cell::RefCell::new(Some((entered, resumed))),
            async move {
                serve_inner(
                    config,
                    &hooks,
                    Some((api, health)),
                    ProcessControl::Disabled,
                )
                .await
            },
        ));
        timeout(Duration::from_secs(10), paused)
            .await
            .unwrap()
            .unwrap();
        PausedServer {
            health: format!("http://{health_address}"),
            resume,
            started,
            task,
            _database: database,
            _serial: serial,
        }
    }

    async fn assert_starting(server: &PausedServer) {
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(HANG_GUARD)
            .build()
            .unwrap();
        let get = |path| client.get(format!("{}{path}", server.health)).send();
        let live = get("/livez").await.expect("liveness must answer");
        assert_eq!(live.status(), StatusCode::OK);
        let ready = get("/readyz").await.expect("readiness must answer");
        assert_eq!(ready.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(ready.headers()[READINESS_PHASE_HEADER], STARTING_PHASE);
        assert!(!server.started.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn health_probes_answer_while_the_ledger_reader_registers() {
        let server = server_paused_at_registration().await;
        assert_starting(&server).await;
        server.task.abort();
        assert!(server.task.await.unwrap_err().is_cancelled());
    }

    #[tokio::test]
    async fn stalled_reader_registration_keeps_its_timeout_diagnostic() {
        let server = server_paused_at_registration().await;
        tokio::time::pause();
        let began = Instant::now();
        let error = server.task.await.unwrap().unwrap_err();
        assert!(began.elapsed() <= STARTUP_BUDGET + Duration::from_secs(1));
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        assert_eq!(
            error.to_string(),
            "Ledger reader registration timed out after 10 seconds during starting. \
             If the SQLite ledger is busy, wait for the active transaction to finish before retrying."
        );
        assert!(!server.started.load(Ordering::SeqCst));
        drop(server.resume);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn termination_during_reader_registration_drains_after_startup() {
        let server = server_paused_at_registration().await;
        let mut observed =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).unwrap();
        let sent = tokio::process::Command::new("kill")
            .args(["-TERM", &std::process::id().to_string()])
            .status()
            .await
            .unwrap();
        assert!(sent.success());
        timeout(Duration::from_secs(5), observed.recv())
            .await
            .unwrap()
            .unwrap();
        assert!(!server.task.is_finished());
        server.resume.send(()).unwrap();
        let exit = timeout(SHUTDOWN_BUDGET * 2, server.task)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert!(matches!(exit, ProcessExit::Stop));
        assert!(server.started.load(Ordering::SeqCst));
    }

    async fn start_router(router: Router) -> (String, tokio::task::JoinHandle<io::Result<()>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let task = tokio::spawn(async move { axum::serve(listener, router).await });
        (base_url, task)
    }

    #[tokio::test]
    async fn readiness_retains_the_transport_cause() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let Err(error) =
            probe_readiness(listener.local_addr().unwrap(), Duration::from_millis(100)).await
        else {
            panic!("an unanswered readiness request must fail the probe");
        };
        assert!(matches!(
            error,
            ReadinessError::Transport(ReadinessTransportError::TimedOut(_))
        ));
        assert_eq!(error.to_string(), "The readiness listener is unavailable");
        assert!(
            std::error::Error::source(&error)
                .is_some_and(|cause| cause.is::<ReadinessTransportError>())
        );
    }

    #[tokio::test]
    async fn readiness_retains_the_unexpected_http_status() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let router =
            Router::new().route("/readyz", get(|| async { StatusCode::SERVICE_UNAVAILABLE }));
        let server = tokio::spawn(async move { axum::serve(listener, router).await });
        let result = probe_readiness(address, READINESS_PROBE_BUDGET).await;
        server.abort();

        let Err(error) = result else {
            panic!("503 without a readiness phase must fail the probe");
        };
        assert!(matches!(
            error,
            ReadinessError::UnexpectedStatus(StatusCode::SERVICE_UNAVAILABLE)
        ));
        assert_eq!(error.to_string(), "The server is not ready");
    }

    #[tokio::test]
    async fn check_ready_classifies_ready_starting_reasons_and_redirects() {
        let state = Arc::new(std::sync::Mutex::new(StatusCode::OK.into_response()));
        let responder = Arc::clone(&state);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let router = Router::new().route(
            "/readyz",
            get(move || {
                let responder = Arc::clone(&responder);
                async move {
                    std::mem::replace(
                        &mut *responder.lock().unwrap(),
                        StatusCode::OK.into_response(),
                    )
                }
            }),
        );
        let server = tokio::spawn(async move { axum::serve(listener, router).await });
        let config = Config::resolve(
            azami_config::ServerFileConfig {
                health_port: Some(address.port()),
                ..Default::default()
            },
            None,
            None,
            |_| Ok(None),
        )
        .unwrap();

        assert!(matches!(
            check_ready(&config).await,
            Ok(ReadinessStatus::Ready)
        ));

        *state.lock().unwrap() = (
            StatusCode::SERVICE_UNAVAILABLE,
            [(READINESS_PHASE_HEADER, STARTING_PHASE)],
        )
            .into_response();
        assert!(matches!(
            check_ready(&config).await,
            Ok(ReadinessStatus::Starting)
        ));

        for reason in [
            ReadinessReason::LeaseExpired,
            ReadinessReason::ProbeTimeout,
            ReadinessReason::ProbeFailed,
            ReadinessReason::Draining,
        ] {
            *state.lock().unwrap() = (
                StatusCode::SERVICE_UNAVAILABLE,
                [(READINESS_REASON_HEADER, reason.code())],
            )
                .into_response();
            let error = check_ready(&config).await.err().unwrap();
            assert!(matches!(error, ReadinessError::Reported(actual) if actual == reason));
            assert_eq!(
                error.to_string(),
                format!("The server is not ready ({})", reason.code())
            );
        }

        *state.lock().unwrap() = (
            StatusCode::SERVICE_UNAVAILABLE,
            [(READINESS_REASON_HEADER, "unlisted_reason")],
        )
            .into_response();
        let error = check_ready(&config).await.err().unwrap();
        assert!(matches!(
            error,
            ReadinessError::UnexpectedStatus(StatusCode::SERVICE_UNAVAILABLE)
        ));
        assert_eq!(error.to_string(), "The server is not ready");

        *state.lock().unwrap() =
            (StatusCode::FOUND, [(header::LOCATION, "/readyz")]).into_response();
        let error = check_ready(&config).await.err().unwrap();
        assert!(matches!(
            error,
            ReadinessError::UnexpectedStatus(StatusCode::FOUND)
        ));
        assert_eq!(error.to_string(), "The server is not ready");

        for unexpected in [StatusCode::NO_CONTENT, StatusCode::INTERNAL_SERVER_ERROR] {
            *state.lock().unwrap() = unexpected.into_response();
            let error = check_ready(&config).await.err().unwrap();
            assert!(matches!(
                error,
                ReadinessError::UnexpectedStatus(actual) if actual == unexpected
            ));
        }

        server.abort();
        let _ = server.await;
        // Windows retries a refused loopback connection for about as long as the normal budget.
        let closed = probe_readiness(config.health_address(), Duration::from_secs(30))
            .await
            .err()
            .unwrap();
        assert!(matches!(
            closed,
            ReadinessError::Transport(ReadinessTransportError::Connect(_))
        ));
        assert_eq!(closed.to_string(), "The readiness listener is unavailable");

        let malformed_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let malformed_addr = malformed_listener.local_addr().unwrap();
        let malformed_server = tokio::spawn(async move {
            use tokio::io::AsyncWriteExt as _;
            let (mut socket, _) = malformed_listener.accept().await.unwrap();
            socket.write_all(b"not-http\r\n\r\n").await.unwrap();
        });
        let malformed = probe_readiness(malformed_addr, READINESS_PROBE_BUDGET)
            .await
            .err()
            .unwrap();
        malformed_server.await.unwrap();
        assert!(matches!(
            malformed,
            ReadinessError::Transport(ReadinessTransportError::Http(_))
        ));
        assert_eq!(
            malformed.to_string(),
            "The readiness listener is unavailable"
        );
    }

    #[tokio::test]
    async fn liveness_succeeds_while_ledger_readiness_is_deferred() {
        let (_phase, probe_phase) = watch::channel(ServerPhase::Starting);
        let (base, task) = start_router(probes(
            probe_phase,
            || async { panic!("a starting server must not attempt a ledger probe") },
            || true,
        ))
        .await;
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let response = client.get(format!("{base}/metrics")).send().await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers()[header::CONTENT_TYPE],
            "application/openmetrics-text; version=1.0.0; charset=utf-8"
        );
        let body = response.text().await.unwrap();
        assert!(body.contains("# TYPE azami_server_readiness_checks counter"));
        assert!(body.contains("# TYPE azami_server_ledger_checks counter"));
        assert!(body.ends_with("# EOF\n"));
        for family in ["readiness", "ledger"] {
            for outcome in ["ready", "unavailable"] {
                assert!(body.contains(&format!(
                    "azami_server_{family}_checks_total{{outcome=\"{outcome}\"}} 0\n"
                )));
            }
        }
        for (path, expected) in [
            ("livez", StatusCode::OK),
            ("readyz", StatusCode::SERVICE_UNAVAILABLE),
        ] {
            let response = client.get(format!("{base}/{path}")).send().await.unwrap();
            assert_eq!(response.status(), expected);
            if path == "readyz" {
                assert_eq!(
                    response.headers().get("azami-readiness").unwrap(),
                    "starting"
                );
            } else {
                assert!(!response.headers().contains_key("azami-readiness"));
            }
            assert!(response.bytes().await.unwrap().is_empty());
        }
        let body = client
            .get(format!("{base}/metrics"))
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap();
        assert!(body.contains("azami_server_readiness_checks_total{outcome=\"unavailable\"} 1\n"));
        assert!(body.contains("azami_server_ledger_checks_total{outcome=\"unavailable\"} 0\n"));
        task.abort();
    }

    #[tokio::test]
    async fn readiness_tracks_ledger_loss_and_recovery_after_startup() {
        let (phase, probe_phase) = watch::channel(ServerPhase::Starting);
        let reachable = Arc::new(AtomicBool::new(true));
        let ledger_reachable = reachable.clone();
        let probe_calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let calls = Arc::clone(&probe_calls);
        let (base, task) = start_router(probes(
            probe_phase,
            move || {
                calls.fetch_add(1, Ordering::Relaxed);
                std::future::ready(ledger_reachable.load(Ordering::Acquire))
            },
            || true,
        ))
        .await;
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let startup = client.get(format!("{base}/readyz")).send().await.unwrap();
        assert_eq!(startup.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(startup.headers()["azami-readiness"], "starting");
        phase.send_replace(ServerPhase::Ready);
        for (is_reachable, expected) in [
            (true, StatusCode::OK),
            (false, StatusCode::SERVICE_UNAVAILABLE),
            (true, StatusCode::OK),
        ] {
            reachable.store(is_reachable, Ordering::Release);
            let live = client.get(format!("{base}/livez")).send().await.unwrap();
            let ready = client.get(format!("{base}/readyz")).send().await.unwrap();
            assert_eq!(live.status(), StatusCode::OK);
            assert_eq!(ready.status(), expected);
            assert!(!ready.headers().contains_key("azami-readiness"));
            assert_eq!(
                ready
                    .headers()
                    .get(READINESS_REASON_HEADER)
                    .map(|value| value.to_str().unwrap()),
                (!is_reachable).then_some("ledger_probe_failed")
            );
        }
        let scrape = || client.get(format!("{base}/metrics"));
        for _ in 0..2 {
            let response = scrape().send().await.unwrap();
            assert_eq!(response.status(), StatusCode::OK);
            let body = response.text().await.unwrap();
            for (family, unavailable) in [("readiness", 2), ("ledger", 1)] {
                assert!(body.contains(&format!(
                    "azami_server_{family}_checks_total{{outcome=\"ready\"}} 2\n"
                )));
                assert!(body.contains(&format!(
                    "azami_server_{family}_checks_total{{outcome=\"unavailable\"}} {unavailable}\n"
                )));
            }
            assert_eq!(
                body.lines().filter(|line| !line.starts_with('#')).count(),
                4
            );
            assert_eq!(probe_calls.load(Ordering::Relaxed), 3);
        }
        phase.send_replace(ServerPhase::Draining);
        let draining = client.get(format!("{base}/readyz")).send().await.unwrap();
        assert_eq!(draining.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert!(!draining.headers().contains_key("azami-readiness"));
        assert_eq!(draining.headers()[READINESS_REASON_HEADER], "draining");
        assert_eq!(probe_calls.load(Ordering::Relaxed), 3);
        task.abort();
    }

    #[tokio::test]
    async fn readiness_requires_a_current_reader_even_when_storage_is_reachable() {
        let sqlite_fixture = azami_storage::test_fixtures::SqliteFixture::new()
            .await
            .unwrap();
        let storage = Arc::new(
            migrate_at_startup(SecretString::from(sqlite_fixture.url()))
                .await
                .unwrap(),
        );
        let reader = Arc::new(storage.register_ledger_reader().await.unwrap());
        let ledger = Arc::new(OnceLock::from((Arc::clone(&storage), Arc::clone(&reader))));
        let (phase, probe_phase) = watch::channel(ServerPhase::Ready);
        let (base, task) = start_router(ledger_probes(probe_phase, ledger)).await;
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let ready = || client.get(format!("{base}/readyz")).send();
        assert_eq!(ready().await.unwrap().status(), StatusCode::OK);

        reader.retire().await.unwrap();
        assert!(storage.is_reachable().await);
        phase.send_replace(ServerPhase::Draining);
        let response = ready().await.unwrap();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            response.headers()[READINESS_REASON_HEADER],
            "ledger_reader_lease_expired"
        );
        task.abort();
    }

    #[tokio::test]
    async fn team_read_reports_an_unavailable_ledger_reader_without_dispatch() {
        let sqlite_fixture = azami_storage::test_fixtures::SqliteFixture::new()
            .await
            .unwrap();
        use azami_protocol::azami::v1::FORMATION_SERVICE_READ_RUN_STATUS_SPEC;

        let storage = migrate_at_startup(SecretString::from(sqlite_fixture.url()))
            .await
            .unwrap();
        let reader = Arc::new(storage.register_ledger_reader().await.unwrap());
        let (_phase, phase) = watch::channel(ServerPhase::Ready);
        let procedure = FORMATION_SERVICE_READ_RUN_STATUS_SPEC.procedure;
        let router = Router::new()
            .route(procedure, axum::routing::post(|| async { StatusCode::OK }))
            .layer(middleware::from_fn_with_state(
                ApiAdmission {
                    reader: Arc::clone(&reader),
                    phase,
                    active: Arc::new(RwLock::new(())),
                },
                admit_api,
            ));
        let (base, task) = start_router(router).await;
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let read = || client.post(format!("{base}{procedure}")).send();
        assert_eq!(read().await.unwrap().status(), StatusCode::OK);

        reader.retire().await.unwrap();
        let response = read().await.unwrap();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(response.headers()[header::CONTENT_TYPE], "application/json");
        assert_eq!(
            response.bytes().await.unwrap(),
            connectrpc::ConnectError::unavailable(azami_protocol::LEDGER_READER_UNAVAILABLE)
                .to_json()
        );
        task.abort();
    }

    #[tokio::test]
    async fn drain_refuses_new_commands_before_releasing_the_worker() {
        let sqlite_fixture = azami_storage::test_fixtures::SqliteFixture::new()
            .await
            .unwrap();
        use azami_protocol::azami::v1 as wire;
        use tokio::sync::Notify;

        let storage = migrate_at_startup(SecretString::from(sqlite_fixture.url()))
            .await
            .unwrap();
        let reader = Arc::new(storage.register_ledger_reader().await.unwrap());
        let (phase, view) = watch::channel(ServerPhase::Ready);
        let active = Arc::new(RwLock::new(()));
        let entered = Arc::new(Notify::new());
        let release = Arc::new(Notify::new());
        let entry_deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        let procedure = wire::WORKER_SERVICE_EXECUTE_FORMATION_ENTRY_SPEC.procedure;
        let heartbeat = wire::WORKER_SERVICE_WORKER_HEARTBEAT_SPEC.procedure;
        let observe = wire::WORKER_SERVICE_REPORT_OBSERVATIONS_SPEC.procedure;
        let receipt = wire::WORKER_SERVICE_RECORD_DELIVERY_RECEIPT_SPEC.procedure;
        let subscribe = wire::WORKER_SERVICE_SUBSCRIBE_DELIVERIES_SPEC.procedure;
        let router = Router::new()
            .route(
                procedure,
                axum::routing::post({
                    let entered = Arc::clone(&entered);
                    let release = Arc::clone(&release);
                    let phase = view.clone();
                    move || async move {
                        entered.notify_one();
                        tokio::time::timeout_at(entry_deadline, release.notified())
                            .await
                            .expect("timed out waiting to release the admitted request");
                        assert!(*phase.borrow() == ServerPhase::Quiescing);
                        StatusCode::OK
                    }
                }),
            )
            .route(heartbeat, axum::routing::post(|| async { StatusCode::OK }))
            .route(observe, axum::routing::post(|| async { StatusCode::OK }))
            .route(receipt, axum::routing::post(|| async { StatusCode::OK }))
            .route(subscribe, axum::routing::post(|| async { StatusCode::OK }))
            .layer(middleware::from_fn_with_state(
                ApiAdmission {
                    reader,
                    phase: view.clone(),
                    active: Arc::clone(&active),
                },
                admit_api,
            ));
        let (base, server) = start_router(router).await;
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(HANG_GUARD)
            .build()
            .unwrap();
        let old = tokio::spawn(client.post(format!("{base}{procedure}")).send());
        tokio::time::timeout_at(entry_deadline, entered.notified())
            .await
            .expect("timed out waiting for the admitted request to reach its handler");
        let deadline = Instant::now() + REQUEST_DRAIN;
        let quiesced = quiesce_api(
            &phase,
            &active,
            deadline,
            std::future::pending(),
            std::future::pending(),
        );
        let new_requests = async {
            for path in [procedure, subscribe] {
                let response = client.post(format!("{base}{path}")).send().await.unwrap();
                assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
                assert_eq!(
                    response.bytes().await.unwrap(),
                    connectrpc::ConnectError::unavailable(
                        azami_protocol::LEDGER_READER_UNAVAILABLE
                    )
                    .to_json()
                );
            }
            for path in [heartbeat, observe, receipt] {
                let response = client.post(format!("{base}{path}")).send().await.unwrap();
                assert_eq!(response.status(), StatusCode::OK);
            }
            assert!(*view.borrow() == ServerPhase::Quiescing);
            release.notify_one();
            assert_eq!(old.await.unwrap().unwrap().status(), StatusCode::OK);
        };
        assert!(tokio::join!(quiesced, new_requests).0.is_none());
        assert!(*view.borrow() == ServerPhase::Draining);
        assert!(Instant::now() < deadline);
        server.abort();
    }

    #[tokio::test]
    async fn quiescing_serves_readiness_on_a_new_connection_while_a_read_is_held() {
        let (phase, view) = watch::channel(ServerPhase::Ready);
        let active = RwLock::new(());
        let admitted_read = active.read().await;
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let probe = axum_server::from_tcp(listener.into_std().unwrap())
            .unwrap()
            .serve(probes(view, || async { true }, || true).into_make_service());
        let quiesced = quiesce_api(
            &phase,
            &active,
            Instant::now() + REQUEST_DRAIN,
            std::future::pending(),
            probe,
        );
        let fresh_probe = async {
            let client = reqwest::Client::builder()
                .no_proxy()
                .timeout(Duration::from_secs(1))
                .build()
                .unwrap();
            let response = client
                .get(format!("http://{address}/readyz"))
                .send()
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
            assert_eq!(response.headers()[READINESS_REASON_HEADER], "draining");
            assert!(*phase.borrow() == ServerPhase::Quiescing);
            drop(admitted_read);
        };
        assert!(tokio::join!(quiesced, fresh_probe).0.is_none());
    }

    #[tokio::test]
    async fn migrated_sqlite_pool_passes_the_ledger_probe() {
        let sqlite_fixture = azami_storage::test_fixtures::SqliteFixture::new()
            .await
            .unwrap();
        let storage = migrate_at_startup(SecretString::from(sqlite_fixture.url()))
            .await
            .unwrap();
        assert!(storage.is_reachable().await);
    }

    #[tokio::test]
    async fn readiness_fails_when_ledger_query_exceeds_budget() {
        let (_phase, probe_phase) = watch::channel(ServerPhase::Ready);
        let (base, task) = start_router(probes(probe_phase, std::future::pending, || true)).await;
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(2))
            .build()
            .unwrap();
        let response = client.get(format!("{base}/readyz")).send().await.unwrap();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            response.headers()[READINESS_REASON_HEADER],
            "ledger_probe_timeout"
        );
        let metrics = client
            .get(format!("{base}/metrics"))
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap();
        assert!(metrics.contains("azami_server_ledger_checks_total{outcome=\"unavailable\"} 1\n"));
        task.abort();
    }

    /// Obtain a Member credential through the Worker RPCs of a running server.
    /// The Worker must already hold the connection generation named "generation".
    pub(crate) async fn exchange_member_credential(
        client: &reqwest::Client,
        base: &str,
        worker_token: &str,
        binding: azami_protocol::azami::v1::MemberCredentialBinding,
    ) -> String {
        use azami_protocol::{
            MEMBER_CREDENTIAL_HEADER, MEMBER_PREPARATION_HEADER,
            azami::v1::{
                ExchangeMemberCredentialRequest, MemberCredentialRevision, ObservationSnapshot,
                ObservedPane, ObservedSession, ReportObservationsRequest,
                report_observations_request,
            },
        };

        let post = |method: &str, body| {
            client
                .post(format!("{base}/azami.v1.WorkerService/{method}"))
                .bearer_auth(worker_token)
                .header(header::CONTENT_TYPE, "application/proto")
                .header("connect-protocol-version", "1")
                .body::<axum::body::Bytes>(body)
        };
        let observations = ReportObservationsRequest {
            connection_generation: "generation".into(),
            sequence: 1,
            report: Some(report_observations_request::Report::Snapshot(Box::new(
                ObservationSnapshot {
                    panes: vec![ObservedPane {
                        pane_id: binding.pane_id.clone(),
                        session: ObservedSession {
                            session_id: binding.session_id.clone(),
                            ..Default::default()
                        }
                        .into(),
                        ..Default::default()
                    }],
                    ..Default::default()
                },
            ))),
            ..Default::default()
        };
        post(
            "ReportObservations",
            connectrpc::codec::encode_proto(&observations).unwrap(),
        )
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
        let prepared = post(
            "PrepareMemberCredential",
            connectrpc::codec::encode_proto(&binding).unwrap(),
        )
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
        let proof = prepared.headers()[MEMBER_PREPARATION_HEADER].clone();
        let revision: MemberCredentialRevision =
            connectrpc::codec::decode_proto(&prepared.bytes().await.unwrap()).unwrap();
        let exchanged = post(
            "ExchangeMemberCredential",
            connectrpc::codec::encode_proto(&ExchangeMemberCredentialRequest {
                binding: binding.into(),
                revision: revision.into(),
                ..Default::default()
            })
            .unwrap(),
        )
        .header(MEMBER_PREPARATION_HEADER, proof)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
        exchanged.headers()[MEMBER_CREDENTIAL_HEADER]
            .to_str()
            .unwrap()
            .to_owned()
    }

    #[tokio::test]
    async fn production_api_distinguishes_retired_rpcs_from_unavailable_admission() {
        use azami_application::{InitialSeating, SeatingCommand};
        use azami_formation::{
            FormationDefinition, MemberId, RoleId, RunId, RunStart, SeatBinding, SeatingActor,
            SeatingChange,
        };
        use azami_protocol::azami::v1::{MemberCredentialBinding, WorkerResources};

        let sqlite_fixture = azami_storage::test_fixtures::SqliteFixture::new()
            .await
            .unwrap();
        let worker_token = "test-only-worker-token";
        let storage = Arc::new(
            migrate_at_startup(SecretString::from(sqlite_fixture.url()))
                .await
                .unwrap(),
        );
        let reader = Arc::new(storage.register_ledger_reader().await.unwrap());
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        azami_storage::test_fixtures::seed_enrolled_worker(
            &storage,
            "node",
            &base,
            &Sha256::digest(worker_token.as_bytes()).into(),
        )
        .await
        .unwrap();
        let (phase, view) = watch::channel(ServerPhase::Ready);
        let workers = Arc::new(
            workers::WorkerTransport::new(
                Arc::clone(&storage),
                Duration::from_secs(30),
                azami_config::ServerCredentialLifetimes::resolve(None).unwrap(),
            )
            .with_server_phase(view.clone()),
        );
        let run = RunId("run:admission-fixture".into());
        workers
            .lifecycle
            .start_with_seating(
                &SeatingCommand {
                    run: &run,
                    command_id: "start-admission-fixture",
                    occurred_at: 1,
                    actor: &SeatingActor::Operator {
                        operator_id: "operator".into(),
                    },
                },
                InitialSeating {
                    start: RunStart {
                        definition: FormationDefinition::from_toml(
                            "version = 1\nid = 'team'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n",
                        )
                        .unwrap(),
                        definition_digest: "fixture".into(),
                        azami_version: "test".into(),
                        policy_version: "1".into(),
                        enrolled_create: None,
                    },
                    operator_id: "operator".into(),
                    communication_tag: None,
                    source_run: None,
                    seats: vec![SeatingChange::Add {
                        role: RoleId("lead".into()),
                        member: MemberId("leader".into()),
                        binding: SeatBinding {
                            window_id: None,
                            node_id: "node".into(),
                            pane_id: "pane".into(),
                            session_id: "session".into(),
                        },
                    }],
                },
                |_| true,
            )
            .await
            .unwrap();
        workers.connections.connect(
            "node",
            "generation",
            WorkerResources::default(),
            vec![azami_protocol::WORKER_OBSERVATIONS_CAPABILITY.into()],
        );
        let router = api_router(
            workers,
            false,
            ApiAdmission {
                reader,
                phase: view,
                active: Arc::new(RwLock::new(())),
            },
        );
        let task = tokio::spawn(async move { axum::serve(listener, router).await });
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(HANG_GUARD)
            .build()
            .unwrap();
        let token = exchange_member_credential(
            &client,
            &base,
            worker_token,
            MemberCredentialBinding {
                run_id: run.0,
                member_id: "leader".into(),
                pane_id: "pane".into(),
                session_id: "session".into(),
                ..Default::default()
            },
        )
        .await;
        for (server_phase, status, code) in [
            (
                ServerPhase::Starting,
                StatusCode::SERVICE_UNAVAILABLE,
                "unavailable",
            ),
            (
                ServerPhase::Ready,
                StatusCode::NOT_IMPLEMENTED,
                "unimplemented",
            ),
            (
                ServerPhase::Quiescing,
                StatusCode::SERVICE_UNAVAILABLE,
                "unavailable",
            ),
            (
                ServerPhase::Draining,
                StatusCode::SERVICE_UNAVAILABLE,
                "unavailable",
            ),
        ] {
            phase.send_replace(server_phase);
            let rpc = "ListMemberPanes";
            let response = client
                .post(format!("{base}/azami.v1.FormationService/{rpc}"))
                .bearer_auth(&token)
                .header(header::CONTENT_TYPE, "application/proto")
                .header("connect-protocol-version", "1")
                .send()
                .await
                .unwrap();
            assert_eq!(response.status(), status, "{rpc}");
            assert_eq!(response.headers()[header::CONTENT_TYPE], "application/json");
            let error: serde_json::Value =
                serde_json::from_slice(&response.bytes().await.unwrap()).unwrap();
            assert_eq!(error["code"], code, "{rpc}");
        }
        phase.send_replace(ServerPhase::Ready);
        for rpc in [
            "AbandonDeliveryInput",
            "CancelAssignment",
            "CloseAssignment",
            "CreateAssignment",
            "SubmitReport",
            "UnknownMethod",
        ] {
            let response = client
                .post(format!("{base}/azami.v1.FormationService/{rpc}"))
                .bearer_auth(&token)
                .header(header::CONTENT_TYPE, "application/proto")
                .header("connect-protocol-version", "1")
                .send()
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE, "{rpc}");
            assert!(response.bytes().await.unwrap().is_empty(), "{rpc}");
        }
        task.abort();
    }

    #[tokio::test]
    async fn api_requires_bearer_authentication_and_has_no_probe_routes() {
        let token = "test-only-client-token";
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let (workers, _sqlite_fixture) = api_auth_fixture(&base, Some(token)).await;
        let router = workers::with_request_origin(api(), false).layer(axum::Extension(workers));
        let task = tokio::spawn(async move { axum::serve(listener, router).await });
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let request = || client.get(format!("{base}/livez"));
        assert_eq!(
            request().send().await.unwrap().status(),
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            request()
                .bearer_auth("wrong-token")
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::UNAUTHORIZED
        );
        for path in ["livez", "readyz", "metrics"] {
            let response = client
                .get(format!("{base}/{path}"))
                .bearer_auth(token)
                .send()
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
            assert!(response.bytes().await.unwrap().is_empty());
        }
        task.abort();
    }
    async fn api_auth_fixture(
        origin: &str,
        token: Option<&str>,
    ) -> (
        Arc<workers::WorkerTransport>,
        azami_storage::test_fixtures::SqliteFixture,
    ) {
        let sqlite_fixture = azami_storage::test_fixtures::SqliteFixture::new()
            .await
            .unwrap();
        let storage = Arc::new(
            Storage::open_ledger(sqlite_fixture.url(), MigrationMode::Explicit)
                .await
                .unwrap(),
        );
        if let Some(token) = token {
            azami_storage::test_fixtures::seed_enrolled_client(
                &storage,
                "fixture-client",
                origin,
                &Sha256::digest(token).into(),
            )
            .await
            .unwrap();
        }
        let workers = Arc::new(workers::WorkerTransport::new(
            storage,
            Duration::from_secs(30),
            azami_config::ServerCredentialLifetimes::resolve(None).unwrap(),
        ));
        (workers, sqlite_fixture)
    }

    #[tokio::test]
    async fn ordinary_api_rejects_even_registered_client_bearers() {
        let client_token = "test-only-client-token";
        let worker_token = "test-only-worker-token";
        let router = || {
            Router::new().route(
                "/actor",
                get(
                    |axum::Extension(_principal): axum::Extension<RunPrincipal>| async move {
                        "member"
                    },
                ),
            )
        };
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        for client_configured in [false, true] {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let base = format!("http://{}", listener.local_addr().unwrap());
            let (workers, _sqlite_fixture) =
                api_auth_fixture(&base, client_configured.then_some(client_token)).await;
            let api = workers::with_request_origin(authenticated_api(router()), false)
                .layer(axum::Extension(workers));
            let task = tokio::spawn(async move { axum::serve(listener, api).await });
            let request = || client.get(format!("{base}/actor"));
            let worker = request().bearer_auth(worker_token).send().await.unwrap();
            assert_eq!(worker.status(), StatusCode::UNAUTHORIZED);
            let old_client = request()
                .bearer_auth("retired-static-client")
                .send()
                .await
                .unwrap();
            assert_eq!(old_client.status(), StatusCode::UNAUTHORIZED);
            let operator = request().bearer_auth(client_token).send().await.unwrap();
            assert_eq!(operator.status(), StatusCode::UNAUTHORIZED);
            task.abort();
        }
    }
}
