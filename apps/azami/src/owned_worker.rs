//! Local rendezvous for the launcher and the MCP adapter's lifetime streams.

use std::{
    collections::HashMap,
    io,
    sync::{Arc, Mutex},
    time::Duration,
};

use crate::owned_mcp::Stream;
use azami_plugin::TargetId;
#[cfg(unix)]
use azami_plugin_herdr::HerdrWorkerHost;
#[cfg(windows)]
use azami_plugin_herdr::windows_owned::WindowsOwnedHost as HerdrWorkerHost;
use serde::Deserialize;
#[cfg(unix)]
use std::path::{Path, PathBuf};
use tokio::{
    io::{AsyncReadExt as _, AsyncWriteExt as _},
    sync::{oneshot, watch},
    task::JoinSet,
    time::timeout,
};

const FRAME_LIMIT: u16 = 1024;
const FRAME_TIMEOUT: Duration = Duration::from_secs(2);
const STARTUP_TIMEOUT: Duration = Duration::from_secs(30);
type Key = [u8; 32];
type Senders = Mutex<HashMap<Key, Option<oneshot::Sender<Stream>>>>;

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Hello {
    Probe,
    Owner {
        key: Key,
        id: [u8; 16],
        pane: String,
        provider_pid: u32,
        provider_image: (u64, u64),
        epoch: String,
        #[serde(default)]
        team: String,
        #[serde(default)]
        member: String,
    },
    Tool {
        key: Key,
    },
}

#[cfg(unix)]
pub(super) fn socket_path(receipt: &Path) -> PathBuf {
    receipt.with_file_name("owned.sock")
}

#[cfg(unix)]
pub(super) fn start_dispatch(
    receipt: &Path,
    executable: &std::fs::File,
    host: Arc<HerdrWorkerHost>,
    worker: azami_client::Client,
    generation: watch::Receiver<Option<azami_client::ConnectedWorker>>,
) -> Option<JoinSet<()>> {
    let listener = crate::managed_worker::Socket::bind(socket_path(receipt)).ok()?;
    host.enable_owned_observations(executable).ok()?;
    Some(dispatch(listener, host, worker, generation))
}

#[cfg(windows)]
pub(super) fn start_windows_dispatch(
    host: Arc<HerdrWorkerHost>,
    worker: azami_client::Client,
    generation: watch::Receiver<Option<azami_client::ConnectedWorker>>,
) -> io::Result<JoinSet<()>> {
    let path = azami_plugin_herdr::windows_owned::rendezvous()?;
    let listener = azami_plugin_herdr::windows_owned::listen(&path)?;
    Ok(dispatch(listener, host, worker, generation))
}

#[cfg(unix)]
type Listener = crate::managed_worker::Socket;
#[cfg(windows)]
type Listener = azami_plugin_herdr::windows_owned::OwnedListener;

fn dispatch(
    listener: Listener,
    host: Arc<HerdrWorkerHost>,
    worker: azami_client::Client,
    generation: watch::Receiver<Option<azami_client::ConnectedWorker>>,
) -> JoinSet<()> {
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
    relay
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

async fn read_hello(socket: &mut Stream) -> io::Result<Hello> {
    let length = socket.read_u16().await?;
    if length == 0 || length > FRAME_LIMIT {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut bytes = vec![0; length as usize];
    socket.read_exact(&mut bytes).await?;
    serde_json::from_slice(&bytes).map_err(io::Error::other)
}

async fn attach(
    mut stream: Stream,
    pending: &Senders,
    host: &HerdrWorkerHost,
    worker: azami_client::Client,
    mut generation: watch::Receiver<Option<azami_client::ConnectedWorker>>,
) -> io::Result<()> {
    #[cfg(windows)]
    host.verify_azami(&stream)?;
    let hello = timeout(FRAME_TIMEOUT, read_hello(&mut stream)).await??;
    match hello {
        Hello::Probe => {
            let epoch = owned_epoch(&generation).ok_or(io::ErrorKind::NotConnected)?;
            timeout(FRAME_TIMEOUT, async {
                stream.write_u8(1).await?;
                stream
                    .write_u16(
                        epoch
                            .len()
                            .try_into()
                            .map_err(|_| io::ErrorKind::InvalidData)?,
                    )
                    .await?;
                stream.write_all(epoch.as_bytes()).await
            })
            .await?
        }
        Hello::Owner {
            key,
            id,
            pane,
            provider_pid,
            provider_image,
            epoch,
            team,
            member,
        } => {
            if pane.is_empty() || pane.len() > 256 || provider_pid == 0 {
                return Err(io::ErrorKind::InvalidData.into());
            }
            if owned_epoch(&generation).as_deref() != Some(epoch.as_str()) {
                return Err(io::ErrorKind::NotConnected.into());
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
            let tool = timeout(STARTUP_TIMEOUT, async {
                stream.write_all(&[1]).await?;
                if stream.read_u8().await? != 1 {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                receive.await.map_err(io::Error::other)
            })
            .await??;
            if owned_epoch(&generation).as_deref() != Some(epoch.as_str()) {
                return Err(io::ErrorKind::NotConnected.into());
            }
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
            let launch = azami_plugin::worker::OwnedLaunch {
                provider: azami_plugin::worker::OwnedLaunchProvider::Codex,
                id,
                connection_generation: epoch.as_str().into(),
            };
            let track = host.track_owned_codex(
                &pane,
                launch,
                (provider_pid, provider_image),
                stream,
                tool,
                {
                    let pane = pane.clone();
                    let epoch = epoch.clone();
                    async move |stream, live, verifier| {
                        let _ = crate::owned_mcp::serve_verified(
                            stream,
                            worker,
                            pane.0,
                            format!("owned:codex:{}", hex::encode(id)),
                            epoch,
                            azami_client::formation_entry::FormationEntryActor {
                                team_id: team,
                                member_id: member,
                                ..Default::default()
                            },
                            (live, verifier),
                        )
                        .await;
                    }
                },
            );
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

fn owned_epoch(
    generation: &watch::Receiver<Option<azami_client::ConnectedWorker>>,
) -> Option<String> {
    generation
        .borrow()
        .as_ref()
        .filter(|worker| worker.supports_observations() && worker.supports_owned_observations())
        .map(|worker| worker.generation().to_owned())
}
