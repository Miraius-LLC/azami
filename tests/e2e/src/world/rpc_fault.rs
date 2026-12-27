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
    http::{Response, header},
};
use tokio::{
    sync::oneshot,
    task::JoinHandle,
    time::{Instant, timeout_at},
};

use super::Result;

const OUTCOME: &str = "/azami.v1.DirectDeliveryService/ReportDirectDeliveryOutcome";
pub const RECEIPT: &str = "/azami.v1.WorkerService/RecordDeliveryReceipt";
pub const PREPARE: &str = "/azami.v1.WorkerService/PrepareFormationEntry";
pub const PERMIT: &str = "/azami.v1.WorkerService/BeginDeliveryInput";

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
    armed: Mutex<Vec<Fault>>,
}

struct Fault {
    path: &'static str,
    marker: Option<&'static str>,
    boundary: Boundary,
    observed: oneshot::Sender<Vec<u8>>,
    forward: oneshot::Receiver<bool>,
}

pub struct Gate {
    observed: oneshot::Receiver<Vec<u8>>,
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
            armed: Mutex::new(Vec::new()),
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

    pub fn arm_queue_report(&self, boundary: Boundary) -> Result<Gate> {
        self.arm(OUTCOME, boundary)
    }

    pub fn arm(&self, path: &'static str, boundary: Boundary) -> Result<Gate> {
        self.arm_matching(path, boundary, None)
    }

    pub fn arm_matching(
        &self,
        path: &'static str,
        boundary: Boundary,
        marker: Option<&'static str>,
    ) -> Result<Gate> {
        let (observed, arrival) = oneshot::channel();
        let (release, forward) = oneshot::channel();
        let mut slot = self.state.armed.lock().unwrap();
        if slot.iter().any(|fault| fault.path == path) {
            return Err(io::Error::other("RPC fault still armed").into());
        }
        slot.push(Fault {
            path,
            marker,
            boundary,
            observed,
            forward,
        });
        Ok(Gate {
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
    pub async fn arrived(&mut self, deadline: Instant) -> Result<Vec<u8>> {
        Ok(timeout_at(deadline, &mut self.observed)
            .await
            .map_err(|_| io::Error::other("configured RPC boundary was not reached"))??)
    }

    pub fn release(self, forward: bool) -> Result<()> {
        self.forward
            .send(forward)
            .map_err(|_| io::Error::other("RPC is no longer held").into())
    }
}

async fn relay(State(state): State<Arc<RelayState>>, front: Request) -> Response<Body> {
    match forward(&state, front).await {
        Ok(response) => response,
        Err(error) => {
            eprintln!("isolated RPC relay: {error}");
            Response::builder().status(502).body(Body::empty()).unwrap()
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
    let fault = {
        let mut armed = state.armed.lock().unwrap();
        let matches_queue = path != OUTCOME || body.windows(2).any(|field| field == [0x18, 7]);
        let matched = armed.iter().position(|fault| {
            matches_queue
                && fault.path == path
                && fault.marker.is_none_or(|marker| {
                    body.windows(marker.len())
                        .any(|field| field == marker.as_bytes())
                })
        });
        matched.map(|index| armed.remove(index))
    };
    let mut after_commit = None;
    if let Some(fault) = fault {
        match fault.boundary {
            Boundary::BeforeWriter => {
                let _ = fault.observed.send(body.to_vec());
                if fault.forward.await != Ok(true) {
                    return Ok(lost_reply());
                }
            }
            Boundary::AfterCommit => after_commit = Some(fault),
        }
    }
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
    let mut response = Response::builder().status(upstream.status());
    *response.headers_mut().unwrap() = upstream.headers().clone();
    response
        .headers_mut()
        .unwrap()
        .remove(header::TRANSFER_ENCODING);
    if let Some(fault) = after_commit {
        let bytes = upstream.error_for_status()?.bytes().await?;
        let _ = fault.observed.send(body.to_vec());
        return if fault.forward.await == Ok(true) {
            Ok(response.body(Body::from(bytes))?)
        } else {
            Ok(lost_reply())
        };
    }
    let chunks = futures_util::stream::try_unfold(upstream, |mut response| async {
        response
            .chunk()
            .await
            .map(|chunk| chunk.map(|bytes| (bytes, response)))
    });
    Ok(response.body(Body::from_stream(chunks))?)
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
