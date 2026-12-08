//! Shared Connect client for the central server.

#![forbid(unsafe_code)]

use std::{error::Error, fmt, io, net::IpAddr, sync::Arc, time::Duration};

use azami_protocol::PICKER_VIEW_CAPABILITY;
use azami_protocol::azami::v1::{
    FormationServiceClient, HandshakeRequest, HandshakeResponse, HandshakeServiceClient,
    ListAssignmentReportsRequest, ListAssignmentReportsResponse, PeerCompatibility,
    StartRunRequest, StartRunResponse, handshake_response::Outcome,
};
pub use azami_protocol::azami::v1::{
    ObservationFreshness, ObservedPane, ObservedSession, PickerPaneObservation, PickerSeat,
    PickerSeating, ReadPickerViewRequest, ReadPickerViewResponse,
};
use connectrpc::{
    ConnectError, ErrorCode,
    client::{BoxFuture, CallOptions, ClientBody, ClientConfig, ClientTransport},
};
use http::{HeaderValue, Request, Response, Uri, header::AUTHORIZATION};
use hyper_rustls::{HttpsConnector, HttpsConnectorBuilder};
use hyper_util::{
    client::legacy::{Client as HyperClient, connect::HttpConnector},
    rt::TokioExecutor,
};
use secrecy::{ExposeSecret, SecretString};
use tokio::time::{Instant, sleep, timeout_at};

const MINIMUM_WIRE_VERSION: u32 = 1;
const HIGHEST_WIRE_VERSION: u32 = 1;
const UNARY_RETRY_DELAY: Duration = Duration::from_millis(25);

/// The credential for the identity the caller intends to authenticate.
pub enum Credential {
    Client(SecretString),
    Worker(SecretString),
    Member(SecretString),
}

impl Credential {
    fn bearer_header(&self) -> Result<HeaderValue, ClientError> {
        let secret = match self {
            Self::Client(secret) | Self::Worker(secret) | Self::Member(secret) => secret,
        };
        let token = secret.expose_secret();
        if token.is_empty()
            || !token
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"-._~+/=".contains(&byte))
        {
            return Err(self.rejected());
        }

        let bearer = SecretString::from(format!("Bearer {token}"));
        let mut header =
            HeaderValue::from_str(bearer.expose_secret()).map_err(|_| self.rejected())?;
        header.set_sensitive(true);
        Ok(header)
    }

    fn rejected(&self) -> ClientError {
        match self {
            Self::Client(_) | Self::Worker(_) => ClientError::AuthenticationFailed,
            Self::Member(_) => ClientError::MemberCredentialRejected,
        }
    }
}

/// Connection failures with stable codes and no raw transport or server text.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ClientError {
    InvalidConfiguration,
    EndpointRejected,
    TlsFailed,
    AuthenticationFailed,
    MemberCredentialRejected,
    ProtocolIncompatible,
    ServerErrorUnknown,
    DeadlineExceeded,
    Unavailable,
    OutcomeUnknown,
}

/// Recovery guidance independent of CLI commands and display language.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RecoveryAction {
    InspectConfiguration,
    RestoreEnrollment,
    RestoreMember,
    UpdateClient,
    CheckVersion,
    RetrySameOperation,
    InspectOutcome,
}

impl ClientError {
    pub fn code(self) -> &'static str {
        match self {
            Self::InvalidConfiguration => "invalid_configuration",
            Self::EndpointRejected => "client_endpoint_rejected",
            Self::TlsFailed => "client_tls_failed",
            Self::AuthenticationFailed => "client_authentication_failed",
            Self::MemberCredentialRejected => "client_member_credential_rejected",
            Self::ProtocolIncompatible => "client_protocol_incompatible",
            Self::ServerErrorUnknown => "client_server_error_unknown",
            Self::DeadlineExceeded => "client_deadline_exceeded",
            Self::Unavailable => "client_unavailable",
            Self::OutcomeUnknown => "client_outcome_unknown",
        }
    }

    /// Whether the caller can repeat the operation with the original inputs.
    pub fn retry_safe(self) -> bool {
        matches!(self, Self::DeadlineExceeded | Self::Unavailable)
    }

    /// Exit classification shared by command and tool surfaces.
    pub fn exit_code(self) -> u8 {
        match self {
            Self::InvalidConfiguration => 78,
            Self::DeadlineExceeded => 7,
            Self::Unavailable => 8,
            Self::OutcomeUnknown => 9,
            Self::EndpointRejected => 10,
            Self::TlsFailed => 11,
            Self::AuthenticationFailed => 12,
            Self::ProtocolIncompatible => 13,
            Self::ServerErrorUnknown => 14,
            Self::MemberCredentialRejected => 15,
        }
    }

    pub fn next_action(self) -> RecoveryAction {
        match self {
            Self::InvalidConfiguration | Self::EndpointRejected | Self::TlsFailed => {
                RecoveryAction::InspectConfiguration
            }
            Self::AuthenticationFailed => RecoveryAction::RestoreEnrollment,
            Self::MemberCredentialRejected => RecoveryAction::RestoreMember,
            Self::ProtocolIncompatible => RecoveryAction::UpdateClient,
            Self::ServerErrorUnknown => RecoveryAction::CheckVersion,
            Self::DeadlineExceeded | Self::Unavailable => RecoveryAction::RetrySameOperation,
            Self::OutcomeUnknown => RecoveryAction::InspectOutcome,
        }
    }
}

impl fmt::Display for ClientError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(self.code())
    }
}

impl Error for ClientError {}

/// Connection inputs supplied by the caller after configuration resolution.
pub struct Client {
    origin: Uri,
    unary_budget: Duration,
    credential: Credential,
}

#[derive(Clone, Copy)]
enum ReplayPolicy {
    ReadOnly,
    RunStart { has_command_id: bool },
}

impl ReplayPolicy {
    fn permits_replay(self, wire_version: u32) -> bool {
        match self {
            Self::ReadOnly => true,
            Self::RunStart { has_command_id } => wire_version == 1 && has_command_id,
        }
    }
}

impl Client {
    pub fn new(
        origin: &str,
        unary_deadline_ms: u64,
        credential: Credential,
    ) -> Result<Self, ClientError> {
        if unary_deadline_ms == 0 {
            return Err(ClientError::InvalidConfiguration);
        }
        Ok(Self {
            origin: validate_origin(origin)?,
            unary_budget: Duration::from_millis(unary_deadline_ms),
            credential,
        })
    }

    /// Authenticate and negotiate one logical connection using the resolved inputs.
    ///
    /// Each invocation, including after a reconnect, negotiates from scratch.
    pub async fn connect(&self) -> Result<u32, ClientError> {
        self.with_one_retry(async |deadline| {
            let (transport, config, bearer) = self.prepare()?;
            let client = HandshakeServiceClient::new(transport, config);
            self.handshake(&client, &bearer, deadline, None).await
        })
        .await
    }

    /// Start a Run using the caller's command identity and Formation payload.
    ///
    /// Wire v1 guarantees a stable result for the same command. Replays retain
    /// the original request, authenticated credential, and configured origin.
    pub async fn start_run(
        &self,
        request: StartRunRequest,
    ) -> Result<StartRunResponse, ClientError> {
        let has_command_id = !request.command_id.trim().is_empty();
        self.formation_unary(
            ReplayPolicy::RunStart { has_command_id },
            None,
            async |client, options| {
                client
                    .start_run_with_options(request.clone(), options)
                    .await
                    .map(|response| response.into_owned())
            },
        )
        .await
    }

    /// Read a page of Assignment reports through an authenticated connection.
    pub async fn list_assignment_reports(
        &self,
        request: ListAssignmentReportsRequest,
    ) -> Result<ListAssignmentReportsResponse, ClientError> {
        self.formation_unary(ReplayPolicy::ReadOnly, None, async |client, options| {
            client
                .list_assignment_reports_with_options(request.clone(), options)
                .await
                .map(|response| response.into_owned())
        })
        .await
    }

    /// Read the pane observations and optional Run seating for a picker.
    pub async fn read_picker_view(
        &self,
        request: ReadPickerViewRequest,
    ) -> Result<ReadPickerViewResponse, ClientError> {
        let view = self
            .formation_unary(
                ReplayPolicy::ReadOnly,
                Some(PICKER_VIEW_CAPABILITY),
                async |client, options| {
                    client
                        .read_picker_view_with_options(request.clone(), options)
                        .await
                        .map(|response| response.into_owned())
                },
            )
            .await?;

        let seating = view.seating.as_option();
        if seating.map(|seating| seating.run_id.as_str()) != request.run_id.as_deref()
            || seating.is_some_and(|seating| seating.seating_plan_revision.is_empty())
        {
            return Err(ClientError::ProtocolIncompatible);
        }
        Ok(view)
    }

    async fn formation_unary<T>(
        &self,
        policy: ReplayPolicy,
        required_capability: Option<&str>,
        call: impl AsyncFn(
            &FormationServiceClient<OriginTransport>,
            CallOptions,
        ) -> Result<T, ConnectError>,
    ) -> Result<T, ClientError> {
        self.with_one_retry(async |deadline| {
            let (transport, config, bearer) = self.prepare()?;
            let handshake = HandshakeServiceClient::new(transport.clone(), config.clone());
            let wire_version = self
                .handshake(&handshake, &bearer, deadline, required_capability)
                .await?;
            let replay_safe = policy.permits_replay(wire_version);
            let client = FormationServiceClient::new(transport, config);
            let options = call_options(&bearer, deadline)?;
            match timeout_at(deadline, call(&client, options)).await {
                Ok(Ok(response)) => Ok(response),
                Ok(Err(error)) => {
                    let unsent = connect_failed_before_dispatch(&error);
                    let error = self.classify_rpc_error(error);
                    Err(if error.retry_safe() && !replay_safe && !unsent {
                        ClientError::OutcomeUnknown
                    } else {
                        error
                    })
                }
                Err(_) if !replay_safe => Err(ClientError::OutcomeUnknown),
                Err(_) => Err(ClientError::DeadlineExceeded),
            }
        })
        .await
    }

    async fn with_one_retry<T>(
        &self,
        attempt: impl AsyncFn(Instant) -> Result<T, ClientError>,
    ) -> Result<T, ClientError> {
        let deadline = Instant::now()
            .checked_add(self.unary_budget)
            .ok_or(ClientError::InvalidConfiguration)?;
        let result = attempt(deadline).await;
        if matches!(&result, Err(ClientError::Unavailable))
            && deadline.saturating_duration_since(Instant::now()) > UNARY_RETRY_DELAY
        {
            sleep(UNARY_RETRY_DELAY).await;
            return attempt(deadline).await;
        }
        result
    }

    fn prepare(&self) -> Result<(OriginTransport, ClientConfig, HeaderValue), ClientError> {
        let bearer = self.credential.bearer_header()?;
        let transport = OriginTransport::new()?;
        Ok((transport, ClientConfig::new(self.origin.clone()), bearer))
    }

    async fn handshake(
        &self,
        client: &HandshakeServiceClient<OriginTransport>,
        bearer: &HeaderValue,
        deadline: Instant,
        required_capability: Option<&str>,
    ) -> Result<u32, ClientError> {
        let options = call_options(bearer, deadline)?;
        let request = HandshakeRequest {
            peer: PeerCompatibility {
                minimum_supported_version: MINIMUM_WIRE_VERSION,
                version: HIGHEST_WIRE_VERSION,
                capabilities: required_capability.into_iter().map(str::to_owned).collect(),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        };
        let response = timeout_at(deadline, client.handshake_with_options(request, options))
            .await
            .map_err(|_| ClientError::DeadlineExceeded)?
            .map_err(|error| self.classify_rpc_error(error))?;
        let response = response.into_owned();
        let version = negotiated_version(&response)?;
        if required_capability.is_some_and(|required| {
            !response
                .peer
                .capabilities
                .iter()
                .any(|capability| capability == required)
        }) {
            return Err(ClientError::ProtocolIncompatible);
        }
        Ok(version)
    }

    fn classify_rpc_error(&self, error: ConnectError) -> ClientError {
        if let Some(failure) = error.source().and_then(transport_failure) {
            return failure;
        }
        match error.code {
            ErrorCode::Unauthenticated => self.credential.rejected(),
            ErrorCode::DeadlineExceeded => ClientError::DeadlineExceeded,
            ErrorCode::Unavailable => ClientError::Unavailable,
            _ => ClientError::ServerErrorUnknown,
        }
    }
}

fn call_options(bearer: &HeaderValue, deadline: Instant) -> Result<CallOptions, ClientError> {
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        return Err(ClientError::DeadlineExceeded);
    }
    Ok(CallOptions::default()
        .with_header(AUTHORIZATION, bearer.clone())
        .with_timeout(remaining))
}

fn connect_failed_before_dispatch(error: &ConnectError) -> bool {
    let mut cause = error.source();
    while let Some(error) = cause {
        if let Some(error) = error.downcast_ref::<hyper_util::client::legacy::Error>() {
            return error.is_connect();
        }
        cause = error.source();
    }
    false
}

fn validate_origin(origin: &str) -> Result<Uri, ClientError> {
    let invalid = ClientError::EndpointRejected;
    let uri: Uri = origin.parse().map_err(|_| invalid)?;
    let authority = uri.authority().ok_or(invalid)?;
    if origin.contains('#')
        || authority.as_str().contains('@')
        || authority.host().is_empty()
        || (authority.as_str() != authority.host()
            && !authority.port_u16().is_some_and(|port| port != 0))
        || uri.path() != "/"
        || uri.query().is_some()
    {
        return Err(invalid);
    }
    match uri.scheme_str() {
        Some("https") => Ok(uri),
        Some("http") if loopback_literal(authority.host()) => Ok(uri),
        _ => Err(invalid),
    }
}

fn loopback_literal(host: &str) -> bool {
    let address = host
        .strip_prefix('[')
        .and_then(|host| host.strip_suffix(']'))
        .unwrap_or(host);
    address.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

fn negotiated_version(response: &HandshakeResponse) -> Result<u32, ClientError> {
    let peer = response
        .peer
        .as_option()
        .ok_or(ClientError::ProtocolIncompatible)?;
    let minimum = MINIMUM_WIRE_VERSION.max(peer.minimum_supported_version);
    let highest = HIGHEST_WIRE_VERSION.min(peer.version);

    // A rejected or malformed handshake cannot authorize any further calls.
    if peer.minimum_supported_version > 0
        && minimum <= highest
        && response.outcome == Some(Outcome::NegotiatedVersion(highest))
    {
        Ok(highest)
    } else {
        Err(ClientError::ProtocolIncompatible)
    }
}

#[derive(Clone)]
struct OriginTransport(HyperClient<HttpsConnector<HttpConnector>, ClientBody>);

impl OriginTransport {
    #[allow(
        deprecated,
        reason = "Use the workspace's Rustls crypto provider explicitly"
    )]
    fn new() -> Result<Self, ClientError> {
        let roots =
            rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        let tls = rustls::ClientConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .map_err(|_| ClientError::TlsFailed)?
        .with_root_certificates(roots)
        .with_no_client_auth();
        // All requests originate from the validated URI, and redirects never reach the connector.
        let connector = HttpsConnectorBuilder::new()
            .with_tls_config(tls)
            .https_or_http()
            .enable_http1()
            .enable_http2()
            .build();
        let mut builder = HyperClient::builder(TokioExecutor::new());
        builder.retry_canceled_requests(false);
        Ok(Self(builder.build(connector)))
    }
}

impl ClientTransport for OriginTransport {
    type ResponseBody = hyper::body::Incoming;
    type Error = ConnectError;

    fn send(
        &self,
        request: Request<ClientBody>,
    ) -> BoxFuture<'static, Result<Response<Self::ResponseBody>, Self::Error>> {
        let pending_response = self.0.request(request);
        Box::pin(async move {
            let response = pending_response.await.map_err(|error| {
                ConnectError::unavailable_from_transport("Connection failed", error)
            })?;
            if response.status().is_redirection() {
                return Err(ConnectError::invalid_argument("Redirect rejected")
                    .with_source(ClientError::EndpointRejected));
            }
            Ok(response)
        })
    }
}

fn transport_failure(mut cause: &(dyn Error + 'static)) -> Option<ClientError> {
    loop {
        if let Some(failure) = cause.downcast_ref::<ClientError>() {
            return Some(*failure);
        }
        if cause.is::<rustls::Error>() {
            return Some(ClientError::TlsFailed);
        }
        // std::io::Error exposes the concrete transport error through get_ref.
        cause = if let Some(error) = cause.downcast_ref::<io::Error>() {
            error.get_ref()?
        } else {
            cause.source()?
        };
    }
}

#[cfg(test)]
mod tests;
