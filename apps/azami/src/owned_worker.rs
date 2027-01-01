//! Local rendezvous for the launcher and the MCP adapter's lifetime streams.

use std::{
    collections::HashMap,
    io,
    sync::{Arc, Mutex},
    time::Duration,
};

use crate::owned_mcp::Stream;
use azami_plugin::TargetId;

use windows::WindowsOwnedHost as LaunchHost;

pub(super) mod windows;
use serde::Deserialize;
use serde::Serialize;
use tokio::{
    io::{AsyncReadExt as _, AsyncWriteExt as _},
    sync::{oneshot, watch},
    task::JoinSet,
    time::timeout,
};

const FRAME_LIMIT: u16 = 1024;
const FRAME_TIMEOUT: Duration = Duration::from_secs(2);
// A submitted attempt can still return correlated turn evidence after its permit expires.
const OWNED_SUBMISSION_REPLY_TIMEOUT: Duration = Duration::from_secs(8);

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(super) enum OwnedDeliveryRequest {
    Ready {
        task_id: String,
    },
    Submit {
        admission_event_id: String,
        task_id: String,
        expires: Duration,
    },
    SubmitMessage {
        reference: String,
        body_bytes: u16,
        expires: Duration,
    },
    CheckMessage {
        reference: String,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(super) enum OwnedDeliveryReply {
    Ready { idle: bool },
    Outcome { outcome: OwnedDeliveryOutcome },
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(super) enum OwnedDeliveryOutcome {
    NotSubmitted,
    Ignored,
    Unknown,
    TurnStarted { turn_id: String },
    MessageReceived,
}

// The rendered frame also includes the reply command and Delivery reference.
pub(super) const MESSAGE_INPUT_LIMIT: usize = azami_cli::team_messages::MESSAGE_BODY_LIMIT + 4096;

type OwnedDestination = (String, String, String);

type DeliveryCheck = std::pin::Pin<Box<dyn std::future::Future<Output = bool> + Send>>;

type MessageCheck = Arc<dyn Fn(String, String, String, String) -> DeliveryCheck + Send + Sync>;

struct LocalOffer {
    team_id: String,
    member_id: String,
    request: LocalDeliveryRequest,
}

enum LocalDeliveryRequest {
    SubmitMessage {
        window: String,
        placement: String,
        reference: String,
        body: String,
        read_only: bool,
        expires: Duration,
        reply: oneshot::Sender<azami_plugin::SubmissionOutcome>,
    },
}

pub(super) struct OwnedTaskRelay {
    owners: Mutex<HashMap<OwnedDestination, tokio::sync::mpsc::Sender<LocalOffer>>>,
}

impl OwnedTaskRelay {
    #[cfg(any(feature = "bundled-herdr", test))]
    fn new() -> Self {
        Self {
            owners: Mutex::default(),
        }
    }

    pub(super) async fn submit_message(
        &self,
        message: azami_plugin::worker::OwnedMessageSubmission<'_>,
    ) -> azami_plugin::SubmissionOutcome {
        use azami_plugin::SubmissionOutcome;

        let Some(sender) = self
            .owners
            .lock()
            .expect("owned relay")
            .get(&(
                message.target.0.clone(),
                message.session.to_owned(),
                message.generation.to_owned(),
            ))
            .cloned()
        else {
            return SubmissionOutcome::Unavailable;
        };
        let Some(clock) = azami_client::suspend_aware_now() else {
            return SubmissionOutcome::Unavailable;
        };
        let Some(remaining) = message
            .deadline
            .checked_duration_since(std::time::Instant::now())
        else {
            return SubmissionOutcome::Unavailable;
        };

        // GetTickCount64 advances in timer ticks. Leave two ticks of margin.
        let remaining = remaining.saturating_sub(Duration::from_millis(32));
        let Some(expires) = clock.checked_add(remaining) else {
            return SubmissionOutcome::Unavailable;
        };
        let (reply, result) = oneshot::channel();
        if sender
            .try_send(LocalOffer {
                team_id: message.team.to_owned(),
                member_id: message.member.to_owned(),
                request: LocalDeliveryRequest::SubmitMessage {
                    window: message.window.to_owned(),
                    placement: message.placement.to_owned(),
                    reference: message.reference.to_owned(),
                    body: message.body.to_owned(),
                    read_only: message.read_only,
                    expires,
                    reply,
                },
            })
            .is_err()
        {
            return SubmissionOutcome::Unavailable;
        }
        result.await.unwrap_or(SubmissionOutcome::Uncertain)
    }

    async fn serve(
        &self,
        mut stream: Stream,
        key: OwnedDestination,
        message_allowed: Option<MessageCheck>,
    ) {
        if message_allowed.is_none() {
            let _ = stream.read_u8().await;
            return;
        }
        let (sender, mut receiver) = tokio::sync::mpsc::channel(1);
        {
            let mut owners = self.owners.lock().unwrap();
            if owners.contains_key(&key) {
                return;
            }
            owners.insert(key.clone(), sender);
        }
        let _registration = core::mem::DropGuard::new(key, |key| {
            self.owners.lock().unwrap().remove(&key);
        });
        loop {
            let offer = tokio::select! {
                biased;
                _ = stream.read_u8() => return,
                offer = receiver.recv() => offer,
            };
            let Some(offer) = offer else { return };
            match offer.request {
                LocalDeliveryRequest::SubmitMessage {
                    window,
                    placement,
                    reference,
                    body,
                    read_only,
                    expires,
                    mut reply,
                } => {
                    use azami_plugin::{HandoffEvidence, NonSubmissionReason, SubmissionOutcome};
                    let not_submitted = || {
                        SubmissionOutcome::DefinitiveNonSubmission(
                            NonSubmissionReason::RejectedBeforeInput,
                        )
                    };
                    let Some(check) = message_allowed.as_ref() else {
                        let _ = reply.send(not_submitted());
                        continue;
                    };
                    if reply.is_closed()
                        || !check(offer.team_id, offer.member_id, placement, window).await
                    {
                        let _ = reply.send(not_submitted());
                        continue;
                    }
                    if reply.is_closed()
                        || azami_client::suspend_aware_now().is_none_or(|now| now >= expires)
                    {
                        let _ = reply.send(not_submitted());
                        continue;
                    }
                    if !read_only && (body.is_empty() || body.len() > MESSAGE_INPUT_LIMIT) {
                        let _ = reply.send(not_submitted());
                        continue;
                    }
                    let request = if read_only {
                        OwnedDeliveryRequest::CheckMessage { reference }
                    } else {
                        OwnedDeliveryRequest::SubmitMessage {
                            reference,
                            body_bytes: u16::try_from(body.len()).expect("bounded Message"),
                            expires,
                        }
                    };
                    let response = tokio::select! {
                        biased;
                        () = reply.closed() => return,
                        response = timeout(OWNED_SUBMISSION_REPLY_TIMEOUT, async {
                            write_delivery_frame(&mut stream, &request).await?;
                            if !read_only {
                                stream.write_all(body.as_bytes()).await?;
                            }
                            read_delivery_frame::<OwnedDeliveryReply>(&mut stream).await
                        }) => response,
                    };
                    let Ok(Ok(OwnedDeliveryReply::Outcome { outcome })) = response else {
                        return;
                    };
                    let _ = reply.send(match outcome {
                        OwnedDeliveryOutcome::MessageReceived => {
                            SubmissionOutcome::ConfirmedHandoff(HandoffEvidence {
                                socket_process: None,
                                receipt_id: None,
                                observed_at: None,
                            })
                        }
                        OwnedDeliveryOutcome::NotSubmitted => not_submitted(),
                        _ => SubmissionOutcome::Uncertain,
                    });
                }
            }
        }
    }
}

pub(super) async fn write_delivery_frame(
    socket: &mut Stream,
    value: &impl Serialize,
) -> io::Result<()> {
    let bytes = serde_json::to_vec(value).map_err(io::Error::other)?;
    let length = u16::try_from(bytes.len())
        .ok()
        .filter(|size| *size <= FRAME_LIMIT)
        .ok_or(io::ErrorKind::InvalidData)?;
    socket.write_u16(length).await?;
    socket.write_all(&bytes).await
}

pub(super) async fn read_delivery_frame<T: serde::de::DeserializeOwned>(
    socket: &mut Stream,
) -> io::Result<T> {
    let length = socket.read_u16().await?;
    if length == 0 || length > FRAME_LIMIT {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut bytes = vec![0; usize::from(length)];
    socket.read_exact(&mut bytes).await?;
    serde_json::from_slice(&bytes).map_err(io::Error::other)
}
const STARTUP_TIMEOUT: Duration = Duration::from_secs(30);
type Key = [u8; 32];
type Senders = Mutex<HashMap<Key, Option<oneshot::Sender<Stream>>>>;

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Hello {
    Probe,
    Caller,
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
        #[serde(default)]
        #[serde(rename = "task_delivery_supported")]
        _task_delivery_supported: bool,
        #[serde(default)]
        message_delivery_supported: bool,
        #[serde(default)]
        resume: bool,
    },
    Tool {
        key: Key,
    },
}

pub(super) fn start_windows_dispatch(
    host: Arc<LaunchHost>,
    worker: azami_client::Client,
    generation: watch::Receiver<Option<azami_client::ConnectedWorker>>,
) -> io::Result<JoinSet<()>> {
    let path = crate::windows_launch::rendezvous()?;
    let listener = crate::windows_launch::listen(&path)?;
    Ok(dispatch(
        listener,
        host.clone(),
        worker,
        generation,
        host.deliveries.clone(),
    ))
}

type Listener = crate::windows_launch::Listener;

fn dispatch(
    listener: Listener,
    host: Arc<LaunchHost>,
    worker: azami_client::Client,
    generation: watch::Receiver<Option<azami_client::ConnectedWorker>>,
    deliveries: Arc<OwnedTaskRelay>,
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
                        let deliveries = Arc::clone(&deliveries);
                        connections.spawn(async move {
                            let _ = attach(stream, &pending, &host, worker, generation,
                                deliveries,
                            ).await;
                        });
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
    host: &LaunchHost,
    worker: azami_client::Client,
    mut generation: watch::Receiver<Option<azami_client::ConnectedWorker>>,
    deliveries: Arc<OwnedTaskRelay>,
) -> io::Result<()> {
    let peer = host.verify_azami(&stream)?;
    let hello = timeout(FRAME_TIMEOUT, read_hello(&mut stream)).await??;
    match hello {
        Hello::Caller => {
            let caller = host.caller(&peer);
            let binding = caller
                .await
                .filter(|(_, _, epoch)| owned_epoch(&generation).as_deref() == Some(epoch))
                .ok_or(io::ErrorKind::PermissionDenied)?;
            let bytes = serde_json::to_vec(&binding).map_err(io::Error::other)?;
            stream
                .write_u16(
                    bytes
                        .len()
                        .try_into()
                        .map_err(|_| io::ErrorKind::InvalidData)?,
                )
                .await?;
            stream.write_all(&bytes).await
        }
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
                stream.write_all(epoch.as_bytes()).await?;
                let messages = generation.borrow().as_ref().is_some_and(|current| {
                    current.generation() == epoch && current.supports_owned_message_delivery()
                });
                // The first flag is unchanged for older owners.
                if messages {
                    stream.write_all(&[0, 1]).await?;
                }
                Ok(())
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
            _task_delivery_supported: _,
            message_delivery_supported,
            resume,
        } => {
            if pane.is_empty() || pane.len() > 256 || provider_pid == 0 {
                return Err(io::ErrorKind::InvalidData.into());
            }
            if owned_epoch(&generation).as_deref() != Some(epoch.as_str()) {
                return Err(io::ErrorKind::NotConnected.into());
            }

            if resume {
                return Err(io::ErrorKind::Unsupported.into());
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
            let launch = azami_plugin::worker::OwnedLaunch {
                provider: azami_plugin::worker::OwnedLaunchProvider::Codex,
                id,
                connection_generation: epoch.as_str().into(),
                task_delivery_supported: false,
                message_delivery_supported: message_delivery_supported
                    && generation
                        .borrow()
                        .as_ref()
                        .is_some_and(|worker| worker.supports_owned_message_delivery()),
                ended_launch_id: None,
            };
            let message_delivery = launch.message_delivery_supported;
            let revoke = async {
                let _ = generation
                    .wait_for(|connected| {
                        connected
                            .as_ref()
                            .is_none_or(|current| current.generation() != epoch)
                    })
                    .await;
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
                    async move |owner, stream, live, verifier: windows::OwnedLaunchVerifier| {
                        let session =
                            azami_client::OwnedSessionProvider::Codex.session_id(&hex::encode(id));
                        let seat = Arc::new(crate::owned_mcp::OwnedSeat::checked(
                            worker,
                            pane.0.clone(),
                            session.clone(),
                            epoch.clone(),
                            azami_client::formation_entry::FormationEntryActor {
                                team_id: team,
                                member_id: member,
                                ..Default::default()
                            },
                            (live, message_delivery),
                            {
                                let verifier = verifier.clone();
                                move || {
                                    let verifier = verifier.clone();
                                    Box::pin(async move { verifier.verify().await })
                                }
                            },
                        ));
                        let check = message_delivery.then(|| {
                            let seat = seat.clone();
                            Arc::new(
                                move |team: String,
                                      member: String,
                                      placement: String,
                                      window: String|
                                      -> DeliveryCheck {
                                    let seat = seat.clone();
                                    let same_window =
                                        verifier.window_id().as_deref() == Some(window.as_str());
                                    Box::pin(async move {
                                        same_window
                                            && seat
                                                .allows_placement(&team, &member, &placement)
                                                .await
                                    })
                                },
                            ) as MessageCheck
                        });
                        tokio::select! {
                            () = deliveries.serve(owner, (pane.0, session, epoch), check) => {}
                            _ = crate::owned_mcp::serve_seat(stream, &seat) => {}
                        }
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
