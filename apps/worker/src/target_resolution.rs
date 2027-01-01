//! Read the current terminal correspondence over the local Worker socket.

use std::{io, path::Path, time::Duration};

use serde::{Deserialize, Serialize};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::UnixStream,
    time::timeout,
};

pub const BUDGET: Duration = Duration::from_secs(2);
const MAX_RESPONSE: u64 = 128 * 1024;

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub sources: Vec<String>,
}

impl Request {
    pub(crate) fn valid(&self) -> bool {
        self.sources.len() <= 256
            && self
                .sources
                .iter()
                .all(|id| !id.is_empty() && id.len() <= 512 && !id.chars().any(char::is_control))
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Target {
    pub source: String,
    pub source_session: Option<String>,
    pub source_window: Option<String>,
    pub target: String,
    pub session: Option<String>,
    pub window: Option<String>,
    /// The Worker verified this window as a terminal attached to a shared agent server.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub shared_terminal: bool,
}

pub async fn call(path: &Path, request: &Request) -> io::Result<Vec<Target>> {
    #[derive(Serialize)]
    struct Envelope<'a> {
        resolve_targets: &'a Request,
    }
    let bytes = serde_json::to_vec(&Envelope {
        resolve_targets: request,
    })
    .map_err(io::Error::other)?;
    timeout(BUDGET, async {
        let mut peer = UnixStream::connect(path).await?;
        peer.write_all(&bytes).await?;
        peer.shutdown().await?;
        let mut response = Vec::new();
        peer.take(MAX_RESPONSE + 1)
            .read_to_end(&mut response)
            .await?;
        if response.len() as u64 > MAX_RESPONSE {
            return Err(io::ErrorKind::InvalidData.into());
        }
        serde_json::from_slice::<Option<Vec<Target>>>(&response)
            .map_err(io::Error::other)?
            .ok_or_else(|| io::ErrorKind::TimedOut.into())
    })
    .await?
}

pub async fn reply(peer: UnixStream, targets: Vec<Target>) {
    if let Ok(bytes) = serde_json::to_vec(&targets) {
        write_reply(peer, &bytes).await;
    }
}

pub async fn reply_expired(peer: UnixStream) {
    write_reply(peer, b"null").await;
}

async fn write_reply(mut peer: UnixStream, bytes: &[u8]) {
    let _ = timeout(BUDGET, peer.write_all(bytes)).await;
}
