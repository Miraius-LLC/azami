//! Shared Connect client for the central server.

#![forbid(unsafe_code)]

use std::{error::Error, fmt, io, net::IpAddr, sync::Arc, time::Duration};

use azami_protocol::azami::v1::{
    HandshakeRequest, HandshakeResponse, HandshakeServiceClient, PeerCompatibility,
    handshake_response::Outcome,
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
const HANDSHAKE_RETRY_DELAY: Duration = Duration::from_millis(25);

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
        }
    }

    /// Whether the caller can repeat the handshake using the same inputs.
    pub fn retry_safe(self) -> bool {
        matches!(self, Self::DeadlineExceeded | Self::Unavailable)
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
        let deadline = Instant::now()
            .checked_add(self.unary_budget)
            .ok_or(ClientError::InvalidConfiguration)?;
        let transport = OriginTransport::new()?;
        let config = ClientConfig::new(self.origin.clone());
        let client = HandshakeServiceClient::new(transport, config);
        let bearer = self.credential.bearer_header()?;
        let result = self.handshake(&client, &bearer, deadline).await;
        if result == Err(ClientError::Unavailable)
            && deadline.saturating_duration_since(Instant::now()) > HANDSHAKE_RETRY_DELAY
        {
            sleep(HANDSHAKE_RETRY_DELAY).await;
            return self.handshake(&client, &bearer, deadline).await;
        }
        result
    }

    async fn handshake(
        &self,
        client: &HandshakeServiceClient<OriginTransport>,
        bearer: &HeaderValue,
        deadline: Instant,
    ) -> Result<u32, ClientError> {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(ClientError::DeadlineExceeded);
        }
        let options = CallOptions::default()
            .with_header(AUTHORIZATION, bearer.clone())
            .with_timeout(remaining);
        let request = HandshakeRequest {
            peer: PeerCompatibility {
                minimum_supported_version: MINIMUM_WIRE_VERSION,
                version: HIGHEST_WIRE_VERSION,
                ..Default::default()
            }
            .into(),
            ..Default::default()
        };
        let response = timeout_at(deadline, client.handshake_with_options(request, options))
            .await
            .map_err(|_| ClientError::DeadlineExceeded)?
            .map_err(|error| self.classify_handshake_error(error))?;
        negotiated_version(&response.into_owned())
    }

    fn classify_handshake_error(&self, error: ConnectError) -> ClientError {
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
