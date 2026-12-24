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
use unix::Launches as LaunchHost;
#[cfg(windows)]
use windows::WindowsOwnedHost as LaunchHost;

#[cfg(unix)]
mod unix;
#[cfg(windows)]
pub(super) mod windows;
use serde::Deserialize;
use serde::Serialize;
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
pub(super) const REATTACH_VERSION: u8 = 2;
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
    #[cfg(unix)]
    Ready {
        task_id: String,
        reply: oneshot::Sender<bool>,
    },
    #[cfg(unix)]
    Submit {
        delivery_id: String,
        bind_event_id: String,
        admission_event_id: String,
        task_id: String,
        expires: Duration,
        reply: oneshot::Sender<azami_worker::OwnedTaskSubmission>,
    },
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
    #[cfg(unix)]
    receipt_socket: PathBuf,
    owners: Mutex<HashMap<OwnedDestination, tokio::sync::mpsc::Sender<LocalOffer>>>,
}

impl OwnedTaskRelay {
    #[cfg(unix)]
    pub(super) fn new(receipt_socket: PathBuf) -> Self {
        Self {
            receipt_socket,
            owners: Mutex::default(),
        }
    }

    #[cfg(windows)]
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
        #[cfg(windows)]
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

    #[cfg(unix)]
    pub(super) async fn deliver(
        &self,
        worker: &azami_client::ConnectedWorker,
        gate: &azami_worker::DeliveryInputGate,
        offer: azami_client::Delivery,
    ) -> Result<(), azami_client::ClientError> {
        let sender = self
            .owners
            .lock()
            .unwrap()
            .get(&(
                offer.pane_id.clone(),
                offer.expected_session_id.clone(),
                worker.generation().to_owned(),
            ))
            .cloned();
        let probe = sender.clone();
        azami_worker::handle_owned_task_offer(
            worker,
            gate,
            offer,
            async |offer| {
                let Some(sender) = probe else { return false };
                let (reply, receive) = oneshot::channel();
                if sender
                    .try_send(LocalOffer {
                        request: LocalDeliveryRequest::Ready {
                            task_id: offer.assignment_id.clone(),
                            reply,
                        },
                        team_id: offer.run_id.clone(),
                        member_id: offer.member_id.clone(),
                    })
                    .is_err()
                {
                    return false;
                }
                receive.await.unwrap_or(false)
            },
            async |offer, bind, permit| {
                let Some(sender) = sender else {
                    return azami_worker::OwnedTaskSubmission::NotSubmitted;
                };
                let (reply, receive) = oneshot::channel();
                if sender
                    .try_send(LocalOffer {
                        request: LocalDeliveryRequest::Submit {
                            admission_event_id: permit.admission_event_id().to_owned(),
                            task_id: offer.assignment_id.clone(),
                            expires: permit.suspend_deadline(),
                            delivery_id: offer.delivery_id.clone(),
                            bind_event_id: bind,
                            reply,
                        },
                        team_id: offer.run_id.clone(),
                        member_id: offer.member_id.clone(),
                    })
                    .is_err()
                {
                    return azami_worker::OwnedTaskSubmission::NotSubmitted;
                }
                receive
                    .await
                    .unwrap_or(azami_worker::OwnedTaskSubmission::Retained)
            },
        )
        .await
    }

    async fn serve(
        &self,
        mut stream: Stream,
        key: OwnedDestination,
        #[cfg(unix)] automatic: bool,
        #[cfg(unix)] allowed: impl Fn(String, String) -> DeliveryCheck + Send,
        message_allowed: Option<MessageCheck>,
    ) {
        #[cfg(windows)]
        let automatic = false;
        if !automatic && message_allowed.is_none() {
            let _ = stream.read_u8().await;
            return;
        }
        #[cfg(unix)]
        let (_, session, generation) = key.clone();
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
                                receipt_id: None,
                                observed_at: None,
                            })
                        }
                        OwnedDeliveryOutcome::NotSubmitted => not_submitted(),
                        _ => SubmissionOutcome::Uncertain,
                    });
                }
                #[cfg(unix)]
                LocalDeliveryRequest::Ready { task_id, reply } => {
                    if !allowed(offer.team_id, offer.member_id).await {
                        let _ = reply.send(false);
                        continue;
                    }
                    let Ok(OwnedDeliveryReply::Ready { idle }) = exchange_delivery_frame(
                        &mut stream,
                        &OwnedDeliveryRequest::Ready { task_id },
                        FRAME_TIMEOUT,
                    )
                    .await
                    else {
                        return;
                    };
                    let _ = reply.send(idle);
                }
                #[cfg(unix)]
                LocalDeliveryRequest::Submit {
                    delivery_id,
                    bind_event_id,
                    admission_event_id,
                    task_id,
                    expires,
                    mut reply,
                } => {
                    if reply.is_closed() {
                        continue;
                    }
                    if !allowed(offer.team_id, offer.member_id).await {
                        let _ = reply.send(azami_worker::OwnedTaskSubmission::NotSubmitted);
                        continue;
                    }
                    if reply.is_closed() {
                        continue;
                    }
                    let request = OwnedDeliveryRequest::Submit {
                        admission_event_id: admission_event_id.clone(),
                        task_id,
                        expires,
                    };
                    let response = tokio::select! {
                        biased;
                        () = reply.closed() => return,
                        response = exchange_delivery_frame(
                            &mut stream, &request, OWNED_SUBMISSION_REPLY_TIMEOUT,
                        ) => response,
                    };
                    let Ok(OwnedDeliveryReply::Outcome { outcome }) = response else {
                        return;
                    };
                    if matches!(outcome, OwnedDeliveryOutcome::NotSubmitted) {
                        let _ = reply.send(azami_worker::OwnedTaskSubmission::NotSubmitted);
                        continue;
                    }
                    if let OwnedDeliveryOutcome::TurnStarted { turn_id } = outcome {
                        use azami_client as wire;
                        let request = wire::RecordDeliveryReceiptRequest {
                            command_id: wire::owned_delivery_receipt_command_id(&delivery_id),
                            require_input_admission: true,
                            receipt: wire::DeliveryReceipt {
                                delivery_id,
                                stage: wire::ReceiptStage::TurnStarted.into(),
                                source: wire::ReceiptSource::OwnedProvider.into(),
                                ..Default::default()
                            }
                            .into(),
                            owned_evidence: wire::OwnedDeliveryEvidence {
                                session_id: session.as_str().into(),
                                bind_event_id,
                                admission_event_id,
                                admission_generation: generation.as_str().into(),
                                turn_id,
                                ..Default::default()
                            }
                            .into(),
                            ..Default::default()
                        };
                        let saved = azami_worker::hook_receipts::forward_owned_receipt(
                            &self.receipt_socket,
                            &request,
                        )
                        .await
                        .is_ok();
                        if !matches!(
                            timeout(FRAME_TIMEOUT, stream.write_u8(u8::from(saved))).await,
                            Ok(Ok(()))
                        ) {
                            return;
                        }
                    }
                    let _ = reply.send(azami_worker::OwnedTaskSubmission::Retained);
                }
            }
        }
    }
}

#[cfg(unix)]
async fn exchange_delivery_frame(
    stream: &mut Stream,
    request: &OwnedDeliveryRequest,
    budget: Duration,
) -> io::Result<OwnedDeliveryReply> {
    timeout(budget, async {
        write_delivery_frame(stream, request).await?;
        read_delivery_frame(stream).await
    })
    .await
    .map_err(io::Error::other)?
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
        task_delivery_supported: bool,
        #[serde(default)]
        message_delivery_supported: bool,
        #[serde(default)]
        resume: bool,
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
    terminal: (
        impl FnOnce(watch::Receiver<unix::PaneLaunches>) -> Result<(), azami_plugin::HostUnavailable>,
        unix::Foreground,
        Arc<dyn azami_plugin::WorkerHost>,
    ),
    worker: azami_client::Client,
    generation: watch::Receiver<Option<azami_client::ConnectedWorker>>,
    deliveries: Arc<OwnedTaskRelay>,
) -> Option<crate::managed_worker::OwnedDispatch> {
    let listener = crate::managed_worker::Socket::bind(socket_path(receipt)).ok()?;
    let (enable_observations, foreground, windows) = terminal;
    let launches = Arc::new(LaunchHost::new(executable, foreground, windows).ok()?);
    enable_observations(launches.subscribe()).ok()?;
    let origin = worker.origin().to_string();
    let tasks = dispatch(listener, launches.clone(), worker, generation, deliveries);
    Some(crate::managed_worker::OwnedDispatch {
        _tasks: tasks,
        prepare_restart: Box::new(move |active| {
            let previous = active.borrow().clone();
            if let Some(previous) = previous {
                launches.prepare_restart(
                    previous.node_id(),
                    &origin,
                    previous.generation(),
                    || {
                        active.send_replace(None);
                    },
                );
            }
        }),
    })
}

#[cfg(windows)]
pub(super) fn start_windows_dispatch(
    host: Arc<LaunchHost>,
    worker: azami_client::Client,
    generation: watch::Receiver<Option<azami_client::ConnectedWorker>>,
) -> io::Result<JoinSet<()>> {
    let path = windows::rendezvous()?;
    let listener = windows::listen(&path)?;
    Ok(dispatch(
        listener,
        host.clone(),
        worker,
        generation,
        host.deliveries.clone(),
    ))
}

#[cfg(unix)]
type Listener = crate::managed_worker::Socket;
#[cfg(windows)]
type Listener = windows::OwnedListener;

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
    #[cfg(windows)]
    let peer = host.verify_azami(&stream)?;
    let hello = timeout(FRAME_TIMEOUT, read_hello(&mut stream)).await??;
    match hello {
        Hello::Caller => {
            #[cfg(unix)]
            let caller = host.caller(&stream);
            #[cfg(windows)]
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
            let task_delivery = cfg!(unix)
                && generation.borrow().as_ref().is_some_and(|current| {
                    current.generation() == epoch && current.supports_owned_task_delivery()
                });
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
                if cfg!(unix) {
                    stream
                        .write_all(&[
                            u8::from(task_delivery),
                            u8::from(messages),
                            REATTACH_VERSION,
                        ])
                        .await?;
                } else if task_delivery || messages {
                    stream.write_u8(u8::from(task_delivery)).await?;
                    if messages {
                        stream.write_u8(1).await?;
                    }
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
            task_delivery_supported,
            message_delivery_supported,
            resume,
        } => {
            if pane.is_empty() || pane.len() > 256 || provider_pid == 0 {
                return Err(io::ErrorKind::InvalidData.into());
            }
            if owned_epoch(&generation).as_deref() != Some(epoch.as_str()) {
                return Err(io::ErrorKind::NotConnected.into());
            }
            #[cfg(windows)]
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
                task_delivery_supported: cfg!(unix)
                    && task_delivery_supported
                    && generation
                        .borrow()
                        .as_ref()
                        .is_some_and(|worker| worker.supports_owned_task_delivery()),
                message_delivery_supported: message_delivery_supported
                    && generation
                        .borrow()
                        .as_ref()
                        .is_some_and(|worker| worker.supports_owned_message_delivery()),
                ended_launch_id: None,
            };
            #[cfg(unix)]
            let automatic = launch.task_delivery_supported;
            let message_delivery = launch.message_delivery_supported;
            #[cfg(unix)]
            let (streams, restart_origin, restart_node) = (
                (stream, tool),
                worker.origin().to_string(),
                generation
                    .borrow()
                    .as_ref()
                    .map(|current| current.node_id().to_owned())
                    .ok_or(io::ErrorKind::NotConnected)?,
            );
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
                #[cfg(unix)]
                streams,
                #[cfg(unix)]
                resume.then_some((restart_node.as_str(), restart_origin.as_str())),
                #[cfg(windows)]
                stream,
                #[cfg(windows)]
                tool,
                {
                    let pane = pane.clone();
                    let epoch = epoch.clone();
                    #[cfg(unix)]
                    let dispatch = async move |owner, stream, live, verifier: unix::OwnedLaunchVerifier| {
                        let session = azami_client::OwnedSessionProvider::Codex.session_id(&hex::encode(id));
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
                            (live, automatic || message_delivery),
                            {
                                let verifier = verifier.clone();
                                move || {
                                    let verifier = verifier.clone();
                                    Box::pin(async move { verifier.verify().await })
                                }
                            },
                        ));
                        let delivery_seat = Arc::clone(&seat);
                        let message_allowed = message_delivery.then(|| {
                            let seat = Arc::clone(&seat);
                            Arc::new(move |team: String, member: String, placement: String, window: String| -> DeliveryCheck {
                                let seat = Arc::clone(&seat);
                                let verifier = verifier.clone();
                                Box::pin(async move {
                                    seat.allows_placement(&team, &member, Some(&placement)).await
                                        && verifier.window_matches(&window).await
                                })
                            }) as MessageCheck
                        });
                        tokio::select! {
                            () = deliveries.serve(owner, (pane.0, session, epoch), automatic,
                                move |team, member| {
                                    let seat = Arc::clone(&delivery_seat);
                                    Box::pin(async move { seat.allows_delivery(&team, &member).await })
                                }, message_allowed,
                            ) => {}
                            _ = crate::owned_mcp::serve_seat(stream, &seat) => {}
                        }
                    };
                    #[cfg(windows)]
                    let dispatch = async move |owner, stream, live, verifier: windows::OwnedLaunchVerifier| {
                        let session = azami_client::OwnedSessionProvider::Codex.session_id(&hex::encode(id));
                        let seat = Arc::new(crate::owned_mcp::OwnedSeat::checked(
                            worker, pane.0.clone(), session.clone(), epoch.clone(),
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
                            Arc::new(move |team: String, member: String, placement: String, window: String| -> DeliveryCheck {
                                let seat = seat.clone();
                                let same_window = verifier.window_id().as_deref() == Some(window.as_str());
                                Box::pin(async move {
                                    same_window && seat.allows_placement(&team, &member, Some(&placement)).await
                                })
                            }) as MessageCheck
                        });
                        tokio::select! {
                            () = deliveries.serve(owner, (pane.0, session, epoch), check) => {}
                            _ = crate::owned_mcp::serve_seat(stream, &seat) => {}
                        }
                    };
                    dispatch
                },
            );
            // Keep the registration alive until its reattach proof has been saved.
            tokio::pin!(track);
            tokio::select! {
                biased;
                () = revoke => {
                    #[cfg(unix)]
                    host.remember_reconnect(&restart_node, &restart_origin, &pane, id, &epoch);
                    Ok(())
                }
                result = &mut track => result.map_err(io::Error::other),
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

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use azami_worker::{
        hook_receipts::{Listener, ReceiptStore},
        receipt_host::{ReceiptChild, ReceiptHost},
    };

    #[tokio::test]
    async fn owned_relay_acknowledges_only_after_the_existing_spool_accepts_evidence() {
        let root = tempfile::tempdir_in("/tmp").unwrap();
        let receipt_path = root.path().join("hooks/receipt.sock");
        let listener = Listener::bind(&receipt_path).unwrap();
        let origin = "http://127.0.0.1:7420";
        let mut store = ReceiptStore::open(root.path(), origin).unwrap();
        store.select_node("node").unwrap();
        let spool = ReceiptHost::new(store).unwrap();
        let child = ReceiptChild {
            origin: origin.into(),
            node: "node".into(),
            instance: "fixture".into(),
            generation: "generation".into(),
        };
        spool
            .attach_with_pid(child.clone(), Some(std::process::id()))
            .unwrap();
        let relay = OwnedTaskRelay::new(receipt_path);
        let (mut owner, worker) = tokio::net::UnixStream::pair().unwrap();
        let launch = "owned:codex:0123456789abcdef0123456789abcdef";
        let key: OwnedDestination = ("pane".into(), launch.into(), "generation".into());
        let foreground = std::sync::atomic::AtomicBool::new(true);
        let drive = async {
            let sender = loop {
                if let Some(sender) = relay.owners.lock().unwrap().get(&key).cloned() {
                    break sender;
                }
                tokio::task::yield_now().await;
            };
            let submit = |team: &str| {
                let (reply, outcome) = oneshot::channel();
                assert!(
                    sender
                        .try_send(LocalOffer {
                            request: LocalDeliveryRequest::Submit {
                                admission_event_id: "unforwarded".into(),
                                task_id: "task:unforwarded".into(),
                                expires: Duration::from_secs(1),
                                delivery_id: "delivery:unforwarded".into(),
                                bind_event_id: "original-bind".into(),
                                reply,
                            },
                            team_id: team.into(),
                            member_id: "member".into(),
                        })
                        .is_ok()
                );
                outcome
            };
            assert!(matches!(
                submit("run:unrelated").await.unwrap(),
                azami_worker::OwnedTaskSubmission::NotSubmitted
            ));
            assert!(
                timeout(Duration::from_millis(20), owner.read_u8())
                    .await
                    .is_err()
            );
            assert!(spool.claim(&child).unwrap().is_none());

            let (reply, received) = oneshot::channel();
            assert!(
                sender
                    .try_send(LocalOffer {
                        request: LocalDeliveryRequest::Ready {
                            task_id: "task:unforwarded".into(),
                            reply,
                        },
                        team_id: "run:fixture".into(),
                        member_id: "member".into(),
                    })
                    .is_ok()
            );
            assert!(matches!(
                read_delivery_frame::<OwnedDeliveryRequest>(&mut owner)
                    .await
                    .unwrap(),
                OwnedDeliveryRequest::Ready { .. }
            ));
            write_delivery_frame(&mut owner, &OwnedDeliveryReply::Ready { idle: true })
                .await
                .unwrap();
            assert!(received.await.unwrap());
            foreground.store(false, std::sync::atomic::Ordering::SeqCst);
            assert!(matches!(
                submit("run:fixture").await.unwrap(),
                azami_worker::OwnedTaskSubmission::NotSubmitted
            ));
            assert!(
                timeout(Duration::from_millis(20), owner.read_u8())
                    .await
                    .is_err()
            );
            assert!(spool.claim(&child).unwrap().is_none());

            foreground.store(true, std::sync::atomic::Ordering::SeqCst);
            let (reply, outcome) = oneshot::channel();
            assert!(
                sender
                    .try_send(LocalOffer {
                        request: LocalDeliveryRequest::Submit {
                            admission_event_id: "original-admission".into(),
                            task_id: "task:owned".into(),
                            expires: Duration::from_secs(1),
                            delivery_id: "delivery:owned".into(),
                            bind_event_id: "original-bind".into(),
                            reply,
                        },
                        team_id: "run:fixture".into(),
                        member_id: "member".into(),
                    })
                    .is_ok()
            );
            assert!(matches!(
                read_delivery_frame::<OwnedDeliveryRequest>(&mut owner).await.unwrap(),
                OwnedDeliveryRequest::Submit { admission_event_id, task_id, .. }
                    if admission_event_id == "original-admission" && task_id == "task:owned"
            ));
            write_delivery_frame(
                &mut owner,
                &OwnedDeliveryReply::Outcome {
                    outcome: OwnedDeliveryOutcome::TurnStarted {
                        turn_id: "original-turn".into(),
                    },
                },
            )
            .await
            .unwrap();
            // The existing listener accepts and saves the evidence before the owner sees ACK.
            assert!(
                timeout(Duration::from_millis(20), owner.read_u8())
                    .await
                    .is_err()
            );
            spool.receive(&listener, None, FRAME_TIMEOUT).await.unwrap();
            assert_eq!(owner.read_u8().await.unwrap(), 1);
            assert!(matches!(
                outcome.await.unwrap(),
                azami_worker::OwnedTaskSubmission::Retained
            ));
            assert!(
                spool
                    .claim_supported(&child, true, false)
                    .unwrap()
                    .is_none()
            );
            let claim = spool.claim(&child).unwrap().unwrap();
            assert_eq!(
                claim.request().command_id,
                "owned-turn-started:delivery:owned"
            );
            let evidence = claim.request().owned_evidence.as_option().unwrap();
            assert_eq!(evidence.session_id, launch);
            assert_eq!(evidence.bind_event_id, "original-bind");
            assert_eq!(evidence.admission_event_id, "original-admission");
            assert_eq!(evidence.admission_generation, "generation");
            assert_eq!(evidence.turn_id, "original-turn");
            drop(owner);
        };
        timeout(Duration::from_secs(5), async {
            tokio::join!(
                relay.serve(
                    worker,
                    ("pane".into(), launch.into(), "generation".into()),
                    true,
                    |team, member| {
                        Box::pin(std::future::ready(
                            team == "run:fixture"
                                && member == "member"
                                && foreground.load(std::sync::atomic::Ordering::SeqCst),
                        ))
                    },
                    None,
                ),
                drive
            );
        })
        .await
        .unwrap();
    }
}
