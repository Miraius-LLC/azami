//! One-shot faults on an isolated Server's RPCs. The Server remains unmodified.

use std::{
    io,
    net::TcpListener,
    path::Path,
    sync::{Arc, Mutex},
};

use axum::{
    Router,
    body::{Body, to_bytes},
    extract::{Request, State},
    http::{Response, StatusCode, header},
    response::IntoResponse,
};
use buffa::{
    DecodeContext, UnknownFieldData,
    encoding::{Tag, decode_unknown_field, skip_field},
};
use tokio::{
    sync::oneshot,
    task::JoinHandle,
    time::{Instant, timeout_at},
};

use super::Result;

pub const OUTCOME: &str = "/azami.v1.DirectDeliveryService/ReportDirectDeliveryOutcome";
pub const RECEIPT: &str = "/azami.v1.WorkerService/RecordDeliveryReceipt";
pub const PREPARE: &str = "/azami.v1.WorkerService/PrepareFormationEntry";
pub const PERMIT: &str = "/azami.v1.WorkerService/BeginDeliveryInput";
pub const DEFERRAL: &str = "/azami.v1.WorkerService/ReportDeliveryDeferral";

#[derive(Clone, Copy, Debug)]
pub enum Boundary {
    BeforeWriter,
    AfterCommit,
}

pub struct Relay {
    pub origin: String,
    state: Arc<RelayState>,
    server: JoinHandle<io::Result<()>>,
}

struct RelayState {
    backend: String,
    client: reqwest::Client,
    armed: Mutex<Option<Fault>>,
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
        let client = reqwest::Client::builder()
            .no_proxy()
            .http1_only()
            .tls_certs_only([reqwest::Certificate::from_pem(&std::fs::read(
                root.join("ca.pem"),
            )?)?])
            .redirect(reqwest::redirect::Policy::none())
            .build()?;
        let state = Arc::new(RelayState {
            backend: backend.to_owned(),
            client,
            armed: Mutex::default(),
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
}

impl Drop for Relay {
    fn drop(&mut self) {
        self.server.abort();
    }
}

impl Gate {
    pub async fn arrived(&mut self, deadline: Instant, id: &str) -> Result<()> {
        let actual = timeout_at(deadline, &mut self.observed)
            .await
            .map_err(|_| {
                io::Error::other(format!("{} did not reach the gate for {id}", self.path))
            })??;
        if actual.as_deref() != Some(id) {
            return Err(io::Error::other(format!("{} did not refer to {id}", self.path)).into());
        }
        Ok(())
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
    let fault = state.armed.lock().unwrap().take_if(|fault| {
        fault.path == path
            && (path != OUTCOME || field(&body, 3) == Some(UnknownFieldData::Varint(7)))
            && fault.marker.is_none_or(|marker| {
                receipt_reference(path, &body).as_deref() == Some(marker.as_bytes())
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
    let upstream = state
        .client
        .request(
            parts.method,
            format!(
                "{}{}",
                state.backend,
                parts.uri.path_and_query().map_or("/", |path| path.as_str())
            ),
        )
        .headers(parts.headers)
        .body(body.clone())
        .send()
        .await?;
    let status = upstream.status();
    let mut headers = upstream.headers().clone();
    headers.remove(header::TRANSFER_ENCODING);
    let response_body = if let Some(fault) = after_commit {
        let bytes = upstream.error_for_status()?.bytes().await?;
        if !fault.resume(&body).await {
            return Ok(lost_reply());
        }
        Body::from(bytes)
    } else {
        Body::from_stream(futures_util::stream::try_unfold(
            upstream,
            |mut response| async {
                Ok::<_, reqwest::Error>(response.chunk().await?.map(|chunk| (chunk, response)))
            },
        ))
    };
    Ok((status, headers, response_body).into_response())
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
