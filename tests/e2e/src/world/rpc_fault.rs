//! One-shot faults on an isolated Server's RPCs. The Server remains unmodified.

use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    net::TcpListener,
    path::Path,
    sync::{Arc, Mutex},
};

use axum::{
    Router,
    body::{Body, to_bytes},
    extract::{Request, State},
    http::{HeaderValue, Response, StatusCode, Version, header},
    response::IntoResponse,
};
use buffa::{
    DecodeContext, UnknownFieldData,
    encoding::{Tag, decode_unknown_field, skip_field},
};
use futures_util::StreamExt as _;
use hyper_rustls::{HttpsConnector, HttpsConnectorBuilder};
use hyper_util::{
    client::legacy::{Client, connect::HttpConnector},
    rt::TokioExecutor,
};
use rustls::pki_types::{CertificateDer, pem::PemObject};
use tokio::{
    sync::{Notify, oneshot},
    task::JoinHandle,
    time::{Instant, timeout_at},
};

use super::Result;

pub const OUTCOME: &str = "/azami.v1.DirectDeliveryService/ReportDirectDeliveryOutcome";
pub const SUBSCRIPTION: &str = "/azami.v1.WorkerService/SubscribeDeliveries";
pub const RECEIPT: &str = "/azami.v1.WorkerService/RecordDeliveryReceipt";
pub const PREPARE: &str = "/azami.v1.WorkerService/PrepareFormationEntry";
pub const PERMIT: &str = "/azami.v1.WorkerService/BeginDeliveryInput";
pub const DEFERRAL: &str = "/azami.v1.WorkerService/ReportDeliveryDeferral";
pub const HEARTBEAT: &str = "/azami.v1.WorkerService/WorkerHeartbeat";
pub const WORKER_HANDSHAKE: &str = "/azami.v1.HandshakeService/Handshake";

#[derive(Clone, Copy, Debug)]
pub enum Boundary {
    BeforeWriter,
    AfterCommit,
    Streaming,
}

pub struct Relay {
    pub origin: String,
    state: Arc<RelayState>,
    server: JoinHandle<io::Result<()>>,
}

struct RelayState {
    backend: String,
    client: Client<HttpsConnector<HttpConnector>, Body>,
    armed: Mutex<Option<Fault>>,
    heartbeat_worker: Mutex<Option<HeaderValue>>,
    started_receipts: Mutex<BTreeMap<Vec<u8>, BTreeSet<Vec<u8>>>>,
    receipt_recorded: Notify,
}

struct Fault {
    path: &'static str,
    marker: Option<&'static str>,
    boundary: Boundary,
    observed: oneshot::Sender<Option<String>>,
    forward: oneshot::Receiver<bool>,
}

pub struct Gate {
    path: &'static str,
    observed: oneshot::Receiver<Option<String>>,
    forward: oneshot::Sender<bool>,
}

impl Relay {
    pub async fn start(root: &Path, backend: &str) -> Result<Self> {
        install_fixture_tls_provider();
        let mut roots = rustls::RootCertStore::empty();
        roots.add(CertificateDer::from_pem_file(root.join("ca.pem"))?)?;
        let provider = rustls::crypto::CryptoProvider::get_default()
            .ok_or_else(|| io::Error::other("fixture TLS provider was not installed"))?;
        let tls = rustls::ClientConfig::builder_with_provider(provider.clone())
            .with_safe_default_protocol_versions()?
            .with_root_certificates(roots)
            .with_no_client_auth();
        let connector = HttpsConnectorBuilder::new()
            .with_tls_config(tls)
            .https_only()
            .enable_http1()
            .build();
        let client = Client::builder(TokioExecutor::new())
            .retry_canceled_requests(false)
            .build(connector);
        let state = Arc::new(RelayState {
            backend: backend.to_owned(),
            client,
            armed: Mutex::default(),
            heartbeat_worker: Mutex::default(),
            started_receipts: Mutex::default(),
            receipt_recorded: Notify::new(),
        });
        let tls = axum_server::tls_rustls::RustlsConfig::from_pem_file(
            root.join("cert.pem"),
            root.join("key.pem"),
        )
        .await?;
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let origin = format!("https://localhost:{}", listener.local_addr()?.port());
        listener.set_nonblocking(true)?;
        let app = Router::new().fallback(relay).with_state(state.clone());
        let server = tokio::spawn(
            axum_server::from_tcp_rustls(listener, tls)?.serve(app.into_make_service()),
        );
        Ok(Self {
            origin,
            state,
            server,
        })
    }

    pub fn arm(
        &self,
        path: &'static str,
        boundary: Boundary,
        marker: Option<&'static str>,
    ) -> Result<Gate> {
        let (observed, arrival) = oneshot::channel();
        let (release, forward) = oneshot::channel();
        let mut slot = self.state.armed.lock().unwrap();
        if slot.is_some() {
            return Err(io::Error::other("RPC fault still armed").into());
        }
        *slot = Some(Fault {
            path,
            marker,
            boundary,
            observed,
            forward,
        });
        Ok(Gate {
            path,
            observed: arrival,
            forward: release,
        })
    }

    pub(crate) fn started_receipts(&self) -> BTreeMap<Vec<u8>, BTreeSet<Vec<u8>>> {
        self.state.started_receipts.lock().unwrap().clone()
    }

    pub(crate) async fn receipt_recorded(&self) {
        self.state.receipt_recorded.notified().await;
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        self.server.abort();
    }
}

impl Gate {
    pub async fn arrived(&mut self, deadline: Instant, id: &str) -> Result<()> {
        let actual = self.observed_reference(deadline).await?;
        if actual.as_deref() != Some(id) {
            return Err(io::Error::other(format!("{} did not refer to {id}", self.path)).into());
        }
        Ok(())
    }

    pub async fn observed_reference(&mut self, deadline: Instant) -> Result<Option<String>> {
        Ok(timeout_at(deadline, &mut self.observed)
            .await
            .map_err(|_| io::Error::other(format!("{} did not reach the gate", self.path)))??)
    }

    pub fn release(self, forward: bool) -> Result<()> {
        self.forward
            .send(forward)
            .map_err(|_| io::Error::other("RPC is no longer held").into())
    }
}

impl Fault {
    async fn resume(self, body: &[u8]) -> bool {
        let reference =
            receipt_reference(self.path, body).and_then(|id| String::from_utf8(id).ok());
        let _ = self.observed.send(reference);
        self.forward.await == Ok(true)
    }
}

async fn relay(State(state): State<Arc<RelayState>>, front: Request) -> Response<Body> {
    match forward(&state, front).await {
        Ok(response) => response,
        Err(error) => {
            eprintln!("isolated RPC relay: {error}");
            StatusCode::BAD_GATEWAY.into_response()
        }
    }
}

async fn forward(state: &RelayState, front: Request) -> Result<Response<Body>> {
    let (mut parts, body) = front.into_parts();
    if let Some(authority) = parts.uri.authority() {
        parts
            .headers
            .insert(header::HOST, authority.as_str().parse()?);
    }
    let path = parts.uri.path();
    let body = to_bytes(body, 1024 * 1024).await?;
    let observed_receipt = (path == RECEIPT
        && parts.headers.get(header::AUTHORIZATION)
            == state.heartbeat_worker.lock().unwrap().as_ref()
        && parts.headers.contains_key(header::AUTHORIZATION))
    .then(|| bytes(&body, 2))
    .flatten()
    .filter(|receipt| field(receipt, 2) == Some(UnknownFieldData::Varint(3)))
    .and_then(|receipt| bytes(&receipt, 1));
    let fault = state.armed.lock().unwrap().take_if(|fault| {
        fault.path == path
            && (path != OUTCOME || field(&body, 3) == Some(UnknownFieldData::Varint(7)))
            && (path != WORKER_HANDSHAKE || bytes(&body, 2).is_some())
            && fault.marker.is_none_or(|marker| {
                receipt_reference(path, &body).as_deref() == Some(marker.as_bytes())
            })
            && (!matches!(path, HEARTBEAT | WORKER_HANDSHAKE) || {
                // The scene arms its first heartbeat before any other Worker
                // starts. Later gates follow that Worker across generations.
                parts
                    .headers
                    .get(header::AUTHORIZATION)
                    .is_some_and(|caller| {
                        state
                            .heartbeat_worker
                            .lock()
                            .unwrap()
                            .get_or_insert_with(|| caller.clone())
                            .as_bytes()
                            == caller.as_bytes()
                    })
            })
    });
    let after_commit = match fault {
        Some(fault) if matches!(fault.boundary, Boundary::BeforeWriter) => {
            if !fault.resume(&body).await {
                return Ok(lost_reply());
            }
            None
        }
        fault => fault,
    };
    parts.uri = format!(
        "{}{}",
        state.backend,
        parts.uri.path_and_query().map_or("/", |path| path.as_str())
    )
    .parse()?;
    parts.version = Version::HTTP_11;
    let (mut response, incoming) = state
        .client
        .request(Request::from_parts(parts, Body::from(body.clone())))
        .await?
        .into_parts();
    response.headers.remove(header::TRANSFER_ENCODING);
    let upstream = Body::new(incoming);
    let response_body = if let Some(Fault {
        boundary: Boundary::Streaming,
        observed,
        forward,
        ..
    }) = after_commit
    {
        if !response.status.is_success() {
            return Err(io::Error::other("subscription did not open").into());
        }
        let generation = body.get(5..).and_then(|message| bytes(message, 1));
        let _ = observed.send(generation.and_then(|id| String::from_utf8(id).ok()));
        let stop = async {
            if forward.await == Ok(true) {
                std::future::pending::<()>().await;
            }
        };
        Body::from_stream(upstream.into_data_stream().take_until(stop))
    } else if let Some(fault) = after_commit {
        if !response.status.is_success() {
            return Err(io::Error::other(format!("held RPC returned {}", response.status)).into());
        }
        let bytes = to_bytes(upstream, 1024 * 1024).await?;
        if !fault.resume(&body).await {
            return Ok(lost_reply());
        }
        Body::from(bytes)
    } else if let Some(delivery) = observed_receipt.filter(|_| response.status.is_success()) {
        let bytes = to_bytes(upstream, 1024 * 1024).await?;
        if let Some(event) = self::bytes(&bytes, 1) {
            state
                .started_receipts
                .lock()
                .unwrap()
                .entry(delivery)
                .or_default()
                .insert(event);
            state.receipt_recorded.notify_one();
        }
        Body::from(bytes)
    } else {
        upstream
    };
    Ok(Response::from_parts(response, response_body))
}

fn receipt_reference(path: &str, body: &[u8]) -> Option<Vec<u8>> {
    match path {
        RECEIPT => bytes(&bytes(body, 2)?, 1),
        PREPARE => bytes(body, 7),
        DEFERRAL => bytes(body, 2),
        _ => bytes(body, 1),
    }
}

fn bytes(body: &[u8], number: u32) -> Option<Vec<u8>> {
    let UnknownFieldData::LengthDelimited(bytes) = field(body, number)? else {
        return None;
    };
    Some(bytes)
}

fn field(mut body: &[u8], number: u32) -> Option<UnknownFieldData> {
    let limit = std::cell::Cell::new(64);
    let context = DecodeContext::new(1, &limit);
    let mut value = None;
    while !body.is_empty() {
        let tag = Tag::decode(&mut body).ok()?;
        if tag.field_number() == number {
            value = Some(decode_unknown_field(tag, &mut body, context).ok()?.data);
        } else {
            skip_field(tag, &mut body).ok()?;
        }
    }
    value
}

fn lost_reply() -> Response<Body> {
    Response::builder()
        .status(200)
        .header(header::CONTENT_TYPE, "application/proto")
        .body(Body::from_stream(futures_util::stream::once(async {
            Err::<String, _>(io::Error::other(
                "fixture disconnected before returning the RPC reply",
            ))
        })))
        .unwrap()
}

#[allow(deprecated)]
fn install_fixture_tls_provider() {
    let _ = rustls::crypto::ring::default_provider().install_default();
}
