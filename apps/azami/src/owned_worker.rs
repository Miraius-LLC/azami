//! Local rendezvous for the launcher and the MCP adapter's lifetime streams.

use std::{
    collections::HashMap,
    io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use azami_plugin::TargetId;
use azami_plugin_herdr::HerdrWorkerHost;
use serde::Deserialize;
use tokio::{
    io::{AsyncReadExt as _, AsyncWriteExt as _},
    net::UnixStream,
    sync::{oneshot, watch},
    task::JoinSet,
    time::timeout,
};

const FRAME_LIMIT: u16 = 1024;
const FRAME_TIMEOUT: Duration = Duration::from_secs(2);
const STARTUP_TIMEOUT: Duration = Duration::from_secs(30);
type Key = [u8; 32];
type Senders = Mutex<HashMap<Key, Option<oneshot::Sender<UnixStream>>>>;

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Hello {
    Owner {
        key: Key,
        id: [u8; 16],
        pane: String,
        provider_pid: u32,
    },
    Tool {
        key: Key,
    },
}

pub(super) fn socket_path(receipt: &Path) -> PathBuf {
    receipt.with_file_name("owned.sock")
}

pub(super) fn start_dispatch(
    receipt: &Path,
    executable: &std::fs::File,
    host: Arc<HerdrWorkerHost>,
    worker: azami_client::Client,
    generation: watch::Receiver<Option<azami_client::ConnectedWorker>>,
) -> Option<JoinSet<()>> {
    let listener = crate::managed_worker::Socket::bind(socket_path(receipt)).ok()?;
    host.enable_owned_observations(executable).ok()?;
    let mut relay = JoinSet::new();
    relay.spawn(async move {
        let mut connections = JoinSet::new();
        let pending = Arc::new(Senders::default());
        loop {
            tokio::select! {
                accepted = listener.accept() => {
                    if let Ok(stream) = accepted {
                        let pending = Arc::clone(&pending);
                        let host = Arc::clone(&host);
                        let worker = worker.clone();
                        let generation = generation.clone();
                        connections.spawn(async move { let _ = attach(stream, &pending, &host, worker, generation).await; });
                    }
                }
                _ = connections.join_next(), if !connections.is_empty() => {}
            }
        }
    });
    Some(relay)
}

struct Pending<'a> {
    senders: &'a Senders,
    key: Key,
}

impl Drop for Pending<'_> {
    fn drop(&mut self) {
        self.senders
            .lock()
            .expect("owned relay registrations")
            .remove(&self.key);
    }
}

async fn read_hello(socket: &mut UnixStream) -> io::Result<Hello> {
    let length = socket.read_u16().await?;
    if length == 0 || length > FRAME_LIMIT {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut bytes = vec![0; length as usize];
    socket.read_exact(&mut bytes).await?;
    serde_json::from_slice(&bytes).map_err(io::Error::other)
}

async fn attach(
    mut stream: UnixStream,
    pending: &Senders,
    host: &HerdrWorkerHost,
    worker: azami_client::Client,
    mut generation: watch::Receiver<Option<azami_client::ConnectedWorker>>,
) -> io::Result<()> {
    let hello = timeout(FRAME_TIMEOUT, read_hello(&mut stream)).await??;
    match hello {
        Hello::Owner {
            key,
            id,
            pane,
            provider_pid,
        } => {
            if pane.is_empty() || pane.len() > 256 || provider_pid == 0 {
                return Err(io::ErrorKind::InvalidData.into());
            }
            let (send, receive) = oneshot::channel();
            {
                let mut senders = pending.lock().expect("owned relay registrations");
                match senders.entry(key) {
                    std::collections::hash_map::Entry::Vacant(entry) => {
                        entry.insert(Some(send));
                    }
                    std::collections::hash_map::Entry::Occupied(_) => {
                        return Err(io::ErrorKind::AlreadyExists.into());
                    }
                }
            }
            let reservation = Pending {
                senders: pending,
                key,
            };
            let (tool, epoch) = timeout(STARTUP_TIMEOUT, async {
                let epoch = generation
                    .wait_for(|worker| {
                        worker
                            .as_ref()
                            .is_some_and(azami_client::ConnectedWorker::supports_owned_observations)
                    })
                    .await
                    .ok()
                    .and_then(|current| {
                        current
                            .as_ref()
                            .map(|worker| worker.generation().to_owned())
                    })
                    .ok_or(io::ErrorKind::NotConnected)?;
                stream.write_all(&[1]).await?;
                if stream.read_u8().await? != 1 {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                let tool = receive.await.map_err(io::Error::other)?;
                Ok::<_, io::Error>((tool, epoch))
            })
            .await??;
            drop(reservation);
            let pane = TargetId(pane);
            let revoke = async {
                let _ = generation
                    .wait_for(|connected| {
                        connected
                            .as_ref()
                            .is_none_or(|current| current.generation() != epoch)
                    })
                    .await;
            };
            let track = host.track_owned_codex(&pane, id, provider_pid, stream, tool, {
                let pane = pane.clone();
                let epoch = epoch.clone();
                async move |stream, live| {
                    let _ = crate::owned_mcp::serve_verified(
                        stream,
                        worker,
                        pane.0,
                        format!("owned:codex:{}", hex::encode(id)),
                        epoch,
                        Default::default(),
                        live,
                    )
                    .await;
                }
            });
            tokio::select! {
                biased;
                () = revoke => Ok(()),
                result = track => result.map_err(io::Error::other),
            }
        }
        Hello::Tool { key } => {
            let send = pending
                .lock()
                .expect("owned relay registrations")
                .get_mut(&key)
                .and_then(Option::take)
                .ok_or(io::ErrorKind::NotFound)?;
            send.send(stream)
                .map_err(|_| io::ErrorKind::BrokenPipe.into())
        }
    }
}
