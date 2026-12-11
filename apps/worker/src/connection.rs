//! Outbound transport lifecycle for a Node Worker.

use std::{
    collections::{VecDeque, hash_map::RandomState},
    future::{Future, pending, poll_fn},
    hash::BuildHasher,
    io::Write as _,
    pin::Pin,
    sync::{Arc, Mutex},
    task::Poll,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

#[cfg(unix)]
use crate::hook_receipts::{MAX_PENDING_RECEIPTS, ReceiptStore};
use crate::{
    delivery::{DeliveryInputGate, defer_capacity_offer, defer_unroutable_offer, delivery_refused},
    host::ObservationReports,
};
use azami_agent_runtime::AgentCatalog;
use azami_client::{
    Client, ClientError, ConnectedWorker, Delivery, DeliveryAction, DeliverySubscription,
    RecordDeliveryReceiptRequest, WorkerHandshake, WorkerResources,
};
use azami_config::WorkerTiming;
use azami_plugin::WorkerHost;
use tokio::{
    sync::Notify,
    time::{Instant, MissedTickBehavior, interval_at, sleep, sleep_until},
};

/// Connect and reconnect the same enrolled Worker until shutdown or a terminal failure.
///
/// The delivery handler owns one admitted delivery. On shutdown or disconnect
/// it may finish while no further offers are admitted from that stream.
pub async fn run_connection(
    client: &Client,
    timing: WorkerTiming,
    shutdown: impl Future<Output = ()>,
    on_connected: impl FnMut(&ConnectedWorker),
    deliver: impl AsyncFnMut(Delivery) -> Result<(), ClientError>,
) -> Result<(), ClientError> {
    run_connection_with_host(client, timing, None, shutdown, on_connected, deliver).await
}

/// Keep the Worker connected and report local observations when both peers support them.
pub async fn run_connection_with_host(
    client: &Client,
    timing: WorkerTiming,
    host: Option<Box<dyn WorkerHost>>,
    shutdown: impl Future<Output = ()>,
    on_connected: impl FnMut(&ConnectedWorker),
    mut deliver: impl AsyncFnMut(Delivery) -> Result<(), ClientError>,
) -> Result<(), ClientError> {
    run_connection_inner(
        client,
        timing,
        host,
        shutdown,
        on_connected,
        async |_, _, offer| deliver(offer).await,
        (
            false,
            async || pending().await,
            log_shutdown_diagnostic,
            HookReceiptQueue::default(),
        ),
    )
    .await
}

/// Keep the Worker connected and supply a per-offer gate to native input handlers.
pub async fn run_connection_with_input_gate(
    client: &Client,
    timing: WorkerTiming,
    host: Option<Box<dyn WorkerHost>>,
    shutdown: impl Future<Output = ()>,
    on_connected: impl FnMut(&ConnectedWorker),
    deliver: impl AsyncFnMut(&DeliveryInputGate, Delivery) -> Result<(), ClientError>,
) -> Result<(), ClientError> {
    run_connection_with_input_gate_and_receipts(
        client,
        timing,
        host,
        shutdown,
        on_connected,
        deliver,
        async || pending().await,
    )
    .await
}

/// Accept local hook Receipts across reconnects and send them using the current subscription.
pub async fn run_connection_with_input_gate_and_receipts(
    client: &Client,
    timing: WorkerTiming,
    host: Option<Box<dyn WorkerHost>>,
    shutdown: impl Future<Output = ()>,
    on_connected: impl FnMut(&ConnectedWorker),
    mut deliver: impl AsyncFnMut(&DeliveryInputGate, Delivery) -> Result<(), ClientError>,
    mut receive_receipt: impl AsyncFnMut() -> Result<RecordDeliveryReceiptRequest, ClientError>,
) -> Result<(), ClientError> {
    run_connection_inner(
        client,
        timing,
        host,
        shutdown,
        on_connected,
        async |_, gate, offer| deliver(gate, offer).await,
        (
            true,
            async || receive_receipt().await.map(ReceiptIntake::from),
            log_shutdown_diagnostic,
            HookReceiptQueue::default(),
        ),
    )
    .await
}

/// Supervise hook Receipts and provide the current Worker to each Delivery handler.
pub async fn run_connection_with_worker_and_receipts(
    client: &Client,
    timing: WorkerTiming,
    host: Option<Box<dyn WorkerHost>>,
    shutdown: impl Future<Output = ()>,
    deliver: impl AsyncFnMut(&ConnectedWorker, &DeliveryInputGate, Delivery) -> Result<(), ClientError>,
    mut receive_receipt: impl AsyncFnMut() -> Result<RecordDeliveryReceiptRequest, ClientError>,
) -> Result<(), ClientError> {
    run_connection_inner(
        client,
        timing,
        host,
        shutdown,
        |_| {},
        deliver,
        (
            true,
            async || receive_receipt().await.map(ReceiptIntake::from),
            log_shutdown_diagnostic,
            HookReceiptQueue::default(),
        ),
    )
    .await
}

/// Supervise locally acknowledged Receipts across Worker and Server restarts.
#[cfg(unix)]
pub async fn run_connection_with_persistent_receipts(
    client: &Client,
    store: ReceiptStore,
    timing: WorkerTiming,
    host: Option<Box<dyn WorkerHost>>,
    shutdown: impl Future<Output = ()>,
    deliver: impl AsyncFnMut(&ConnectedWorker, &DeliveryInputGate, Delivery) -> Result<(), ClientError>,
    receive_receipt: impl AsyncFnMut() -> Result<ReceiptIntake, ClientError>,
) -> Result<(), ClientError> {
    let receipts = HookReceiptQueue::from_store(store)?;
    run_connection_inner(
        client,
        timing,
        host,
        shutdown,
        |_| {},
        deliver,
        (true, receive_receipt, log_shutdown_diagnostic, receipts),
    )
    .await
}

async fn run_connection_inner(
    client: &Client,
    timing: WorkerTiming,
    host: Option<Box<dyn WorkerHost>>,
    shutdown: impl Future<Output = ()>,
    on_connected: impl FnMut(&ConnectedWorker),
    deliver: impl AsyncFnMut(&ConnectedWorker, &DeliveryInputGate, Delivery) -> Result<(), ClientError>,
    (input_gate_enabled, receive_receipt, report_shutdown, receipts): (
        bool,
        impl AsyncFnMut() -> Result<ReceiptIntake, ClientError>,
        impl FnOnce(UnconfirmedHookReceipt),
        HookReceiptQueue,
    ),
) -> Result<(), ClientError> {
    let stop_intake = Notify::new();
    let mut stopping = false;
    let shutdown = async {
        shutdown.await;
        stopping = true;
        stop_intake.notify_one();
    };
    let intake = async {
        tokio::select! {
            biased;
            () = stop_intake.notified() => pending().await,
            result = receipts.collect(receive_receipt, timing.reconnect_initial_delay) => result,
        }
    };
    let result = tokio::select! {
        biased;
        result = run_connections(
            client, timing, host, shutdown, on_connected, deliver, (input_gate_enabled, &receipts),
        ) => result,
        result = intake => result,
    };
    if stopping && let Some(diagnostic) = receipts.shutdown_diagnostic() {
        report_shutdown(diagnostic);
    }
    result
}

#[derive(serde::Serialize)]
#[serde(tag = "event")]
enum ConnectionEvent {
    #[serde(rename = "worker_connection_lost")]
    Lost { reason: &'static str },
    #[serde(rename = "worker_reconnect_attempt")]
    Attempt { attempt: u64, backoff_ms: u128 },
    #[serde(rename = "worker_reconnected")]
    Recovered { disconnected_ms: u128 },
}

fn log_connection_event(event: ConnectionEvent) {
    #[derive(serde::Serialize)]
    struct Record {
        level: &'static str,
        timestamp_unix_ms: Option<u128>,
        #[serde(flatten)]
        event: ConnectionEvent,
    }

    let record = Record {
        level: "info",
        timestamp_unix_ms: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .ok()
            .map(|elapsed| elapsed.as_millis()),
        event,
    };
    if let Ok(line) = serde_json::to_string(&record) {
        let _ = writeln!(std::io::stderr().lock(), "{line}");
    }
}

struct Outage {
    started_at: Instant,
    attempts: u64,
}

async fn run_connections(
    client: &Client,
    timing: WorkerTiming,
    mut host: Option<Box<dyn WorkerHost>>,
    shutdown: impl Future<Output = ()>,
    mut on_connected: impl FnMut(&ConnectedWorker),
    mut deliver: impl AsyncFnMut(
        &ConnectedWorker,
        &DeliveryInputGate,
        Delivery,
    ) -> Result<(), ClientError>,
    (input_gate_enabled, receipts): (bool, &HookReceiptQueue),
) -> Result<(), ClientError> {
    tokio::pin!(shutdown);
    let mut reports: Option<ObservationReports> = None;
    let mut delay = timing.reconnect_initial_delay;
    let mut outage: Option<Outage> = None;
    let report = WorkerHandshake {
        heartbeat_interval_ms: timing.heartbeat_interval_ms.get(),
        resources: WorkerResources {
            operating_system: Some(std::env::consts::OS.to_owned()),
            architecture: Some(std::env::consts::ARCH.to_owned()),
            logical_cpus: std::thread::available_parallelism()
                .ok()
                .and_then(|count| u32::try_from(count.get()).ok()),
            ..WorkerResources::default()
        }
        .into(),
        ..WorkerHandshake::default()
    };

    loop {
        let attempt = async {
            let reports_observations = host.is_some() || reports.is_some();
            let worker = if input_gate_enabled {
                client
                    .connect_input_worker(report.clone(), reports_observations)
                    .await?
            } else if reports_observations {
                client.connect_observing_worker(report.clone()).await?
            } else {
                client.connect_worker(report.clone()).await?
            };
            let subscription = worker.subscribe_deliveries().await?;
            Ok::<_, ClientError>((worker, subscription))
        };
        let connected = tokio::select! {
            biased;
            () = &mut shutdown => return Ok(()),
            result = attempt => result,
        };
        let failure = match connected {
            Ok((worker, subscription)) => {
                #[cfg(unix)]
                receipts.select_node(worker.node_id())?;
                let observation_reports = if worker.supports_observations() {
                    if let Some(host) = host.take() {
                        let catalog = AgentCatalog::bundled()
                            .map_err(|_| ClientError::InvalidConfiguration)?;
                        reports = Some(ObservationReports::for_host(
                            host,
                            worker.generation().into(),
                            Arc::new(catalog),
                        ));
                    }
                    if let Some(producer) = &mut reports {
                        producer.restart(worker.generation().into());
                    }
                    reports.as_mut()
                } else {
                    None
                };
                if let Some(outage) = outage.take() {
                    log_connection_event(ConnectionEvent::Recovered {
                        disconnected_ms: outage.started_at.elapsed().as_millis(),
                    });
                }
                on_connected(&worker);
                let mut renewed = false;
                let result = serve_connection(
                    &worker,
                    subscription,
                    timing,
                    shutdown.as_mut(),
                    &mut renewed,
                    (&mut deliver, receipts),
                    observation_reports,
                )
                .await;
                if renewed {
                    delay = timing.reconnect_initial_delay;
                }
                match result {
                    ConnectionEnd::Stopped(result) => return result,
                    ConnectionEnd::Disconnected(failure) => {
                        outage = Some(Outage {
                            started_at: Instant::now(),
                            attempts: 0,
                        });
                        log_connection_event(ConnectionEvent::Lost {
                            reason: failure.code(),
                        });
                        failure
                    }
                }
            }
            Err(failure) => failure,
        };
        if !should_reconnect(failure) {
            return Err(failure);
        }
        let backoff = reconnect_wait(delay, timing.reconnect_max_delay);
        tokio::select! {
            biased;
            () = &mut shutdown => return Ok(()),
            () = sleep(backoff) => {}
        }
        if let Some(outage) = &mut outage {
            outage.attempts = outage.attempts.saturating_add(1);
            if outage.attempts.is_power_of_two() {
                log_connection_event(ConnectionEvent::Attempt {
                    attempt: outage.attempts,
                    backoff_ms: backoff.as_millis(),
                });
            }
        }
        delay = next_retry_delay(delay, timing.reconnect_max_delay);
    }
}

async fn serve_connection(
    worker: &ConnectedWorker,
    mut subscription: DeliverySubscription,
    timing: WorkerTiming,
    mut shutdown: Pin<&mut impl Future<Output = ()>>,
    renewed: &mut bool,
    (deliver, receipt_slot): (
        &mut impl AsyncFnMut(&ConnectedWorker, &DeliveryInputGate, Delivery) -> Result<(), ClientError>,
        &HookReceiptQueue,
    ),
    reports: Option<&mut ObservationReports>,
) -> ConnectionEnd {
    let heartbeat = Duration::from_millis(timing.heartbeat_interval_ms.get());
    let (renewed_tx, renewed_rx) = tokio::sync::watch::channel(false);
    let renew = async {
        let mut interval = interval_at(Instant::now() + heartbeat, heartbeat);
        interval.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            interval.tick().await;
            if let Err(error) = worker.heartbeat().await {
                return error;
            }
            renewed_tx.send_if_modified(|value| {
                let was_new = !*value;
                *value = true;
                was_new
            });
        }
    };
    let report = async {
        match reports {
            Some(reports) => reports.send_until_disconnected(worker, timing).await,
            None => pending().await,
        }
    };
    let stop_receipts = Notify::new();
    let receipts = async {
        if worker.supports_delivery_receipts() {
            forward_receipts(&stop_receipts, receipt_slot, async |request| {
                worker.record_delivery_receipt(request).await.map(|_| ())
            })
            .await
        } else {
            stop_receipts.notified().await;
            Ok(())
        }
    };
    tokio::pin!(renew, report, receipts);
    let mut queued = None;
    let result = loop {
        let offer = tokio::select! {
            biased;
            () = &mut shutdown => break Ok(()),
            error = &mut renew => break Err(error),
            error = &mut report => break Err(error),
            result = &mut receipts => break result,
            offer = async {
                match queued.take() {
                    Some(offer) => Ok(Some(offer)),
                    None => subscription.receive().await,
                }
            } => offer,
        };
        let offer = match offer {
            Ok(Some(offer)) => offer,
            Ok(None) => break Err(ClientError::Unavailable),
            Err(error) => break Err(error),
        };
        if !worker.supports_delivery_input() {
            if offer.action.as_known() == Some(DeliveryAction::HandOff)
                && let Err(error) = defer_unroutable_offer(worker, offer).await
            {
                break Err(error);
            }
            continue;
        }
        let input = DeliveryInputGate::for_offer(&offer, worker.generation());
        let delivery = deliver(worker, &input, offer);
        tokio::pin!(delivery);
        let stop = async {
            tokio::select! {
                biased;
                () = &mut shutdown => Ok(()),
                error = &mut renew => Err(error),
                error = &mut report => Err(error),
                result = &mut receipts => result,
            }
        };
        let interrupted = supervise_delivery(
            async || subscription.receive().await,
            |offer| defer_capacity_offer(worker, offer),
            stop,
            delivery.as_mut(),
            &input,
            &mut queued,
        )
        .await;
        match interrupted {
            DeliveryStep::Completed(Ok(())) => {}
            DeliveryStep::Completed(Err(error)) if delivery_refused(&error) => {
                eprintln!("Delivery rejected: {error}");
            }
            DeliveryStep::Completed(Err(error)) => break Err(error),
            DeliveryStep::Interrupted {
                reason,
                completed,
                capacity_report,
            } => {
                *renewed = *renewed_rx.borrow();
                if reason.is_ok() {
                    stop_receipts.notify_one();
                    let finish_delivery = async {
                        let (delivery, capacity) = tokio::join!(
                            async {
                                match completed {
                                    Some(result) => result,
                                    None => delivery.await,
                                }
                            },
                            async {
                                match capacity_report {
                                    Some(report) => report.await,
                                    None => Ok(()),
                                }
                            }
                        );
                        delivery
                            .or_else(|error| {
                                if delivery_refused(&error) {
                                    Ok(())
                                } else {
                                    Err(error)
                                }
                            })
                            .and(capacity)
                    };
                    return finish_delivery_interruption(
                        Ok(()),
                        None,
                        drain_connection(finish_delivery, receipts, renew),
                        subscription,
                    )
                    .await;
                }
                return finish_delivery_interruption(reason, completed, delivery, subscription)
                    .await;
            }
        }
    };
    *renewed = *renewed_rx.borrow();
    if result.is_ok() {
        stop_receipts.notify_one();
        return finish_delivery_interruption(
            Ok(()),
            None,
            drain_connection(std::future::ready(Ok(())), receipts, renew),
            subscription,
        )
        .await;
    }
    ConnectionEnd::from_result(result)
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error(
    "worker_shutdown_receipt_unconfirmed: Hook Receipt for Delivery {delivery_id:?} was not confirmed recorded before Worker shutdown{}", if *saved_locally { "; saved locally for retry by the replacement Worker" } else { "" }
)]
struct UnconfirmedHookReceipt {
    delivery_id: String,
    saved_locally: bool,
}

fn log_shutdown_diagnostic(diagnostic: UnconfirmedHookReceipt) {
    eprintln!("{diagnostic}");
}

#[cfg(not(unix))]
const MAX_PENDING_RECEIPTS: usize = 64;
const READER_GATE_INITIAL_DELAY: Duration = Duration::from_millis(250);
const READER_GATE_MAX_DELAY: Duration = Duration::from_secs(5);

struct PendingHookReceipt {
    request: RecordDeliveryReceiptRequest,
    retry_at: Instant,
    retry_delay: Duration,
}

impl PendingHookReceipt {
    fn new(request: RecordDeliveryReceiptRequest) -> Self {
        Self {
            request,
            retry_at: Instant::now(),
            retry_delay: READER_GATE_INITIAL_DELAY,
        }
    }

    fn defer(&mut self, now: Instant) {
        self.retry_at = now + self.retry_delay;
        self.retry_delay = next_retry_delay(self.retry_delay, READER_GATE_MAX_DELAY);
    }
}

/// A validated Receipt and an optional local peer awaiting durable acknowledgement.
pub struct ReceiptIntake {
    request: RecordDeliveryReceiptRequest,
    #[cfg(unix)]
    peer: Option<tokio::net::UnixStream>,
}

impl From<RecordDeliveryReceiptRequest> for ReceiptIntake {
    fn from(request: RecordDeliveryReceiptRequest) -> Self {
        Self {
            request,
            #[cfg(unix)]
            peer: None,
        }
    }
}

#[cfg(unix)]
impl ReceiptIntake {
    /// Associate a validated Receipt with its original local socket.
    pub fn from_peer(request: RecordDeliveryReceiptRequest, peer: tokio::net::UnixStream) -> Self {
        Self {
            request,
            peer: Some(peer),
        }
    }
}

#[derive(Default)]
struct HookReceiptQueue {
    pending: Mutex<VecDeque<PendingHookReceipt>>,
    #[cfg(unix)]
    store: Mutex<Option<ReceiptStore>>,
    ready: Notify,
    settled: Notify,
}

impl HookReceiptQueue {
    #[cfg(unix)]
    fn from_store(store: ReceiptStore) -> Result<Self, ClientError> {
        let receipts = Self::default();
        receipts.load(&store)?;
        *receipts.store.lock().expect("hook Receipt store") = Some(store);
        Ok(receipts)
    }

    #[cfg(unix)]
    fn load(&self, store: &ReceiptStore) -> Result<(), ClientError> {
        let requests = store.load().map_err(receipt_store_error)?;
        let mut pending = self.pending.lock().expect("hook Receipt queue");
        *pending = requests.into_iter().map(PendingHookReceipt::new).collect();
        self.ready.notify_one();
        self.settled.notify_one();
        Ok(())
    }

    #[cfg(unix)]
    fn select_node(&self, node: &str) -> Result<(), ClientError> {
        if let Some(store) = self.store.lock().expect("hook Receipt store").as_mut()
            && store.select_node(node).map_err(receipt_store_error)?
        {
            self.load(store)?;
        }
        Ok(())
    }

    fn shutdown_diagnostic(&self) -> Option<UnconfirmedHookReceipt> {
        #[cfg(unix)]
        let saved_locally = self.store.lock().expect("hook Receipt store").is_some();
        #[cfg(not(unix))]
        let saved_locally = false;
        let pending = self.pending.lock().expect("hook Receipt queue");
        let receipt = pending.front()?.request.receipt.as_option()?;
        Some(UnconfirmedHookReceipt {
            delivery_id: receipt.delivery_id.clone(),
            saved_locally,
        })
    }

    fn push(&self, request: RecordDeliveryReceiptRequest) {
        self.pending
            .lock()
            .expect("hook Receipt queue")
            .push_back(PendingHookReceipt::new(request));
        self.ready.notify_one();
    }

    async fn collect(
        &self,
        mut receive: impl AsyncFnMut() -> Result<ReceiptIntake, ClientError>,
        retry_delay: Duration,
    ) -> Result<(), ClientError> {
        loop {
            let full =
                self.pending.lock().expect("hook Receipt queue").len() >= MAX_PENDING_RECEIPTS;
            if full {
                self.settled.notified().await;
                continue;
            }
            let request = match receive().await {
                Err(error) if error.retry_safe() => {
                    sleep(retry_delay).await;
                    continue;
                }
                result => result?,
            };
            let ReceiptIntake {
                request,
                #[cfg(unix)]
                peer,
            } = request;
            #[cfg(unix)]
            {
                let saved = self
                    .store
                    .lock()
                    .expect("hook Receipt store")
                    .as_ref()
                    .map_or(Ok(()), |store| store.save(&request));
                if let Err(error) = saved {
                    let delivery_id = request
                        .receipt
                        .as_option()
                        .map_or("unknown", |receipt| &receipt.delivery_id);
                    eprintln!(
                        "Hook receipt not accepted for Delivery {delivery_id}: {}",
                        error.kind()
                    );
                    continue;
                }
            }
            let duplicate = self
                .pending
                .lock()
                .expect("hook Receipt queue")
                .iter()
                .any(|item| item.request == request);
            if !duplicate {
                self.push(request);
            }
            #[cfg(unix)]
            if let Some(mut peer) = peer {
                use tokio::io::AsyncWriteExt as _;

                // A lost ACK leaves the original saved evidence pending.
                let _ = tokio::time::timeout(
                    Duration::from_millis(25),
                    peer.write_all(crate::hook_receipts::DURABLE_ACK),
                )
                .await;
            }
        }
    }
}

#[cfg(unix)]
fn receipt_store_error(error: std::io::Error) -> ClientError {
    eprintln!(
        "Worker could not access its hook receipt queue: {}",
        error.kind()
    );
    ClientError::InvalidConfiguration
}

async fn forward_receipts(
    stop: &Notify,
    receipts: &HookReceiptQueue,
    mut submit: impl AsyncFnMut(RecordDeliveryReceiptRequest) -> Result<(), ClientError>,
) -> Result<(), ClientError> {
    #[cfg(unix)]
    let durable = receipts.store.lock().expect("hook Receipt store").is_some();
    loop {
        #[cfg(unix)]
        if durable {
            // Let any started submission finish and leave the rest on disk.
            tokio::select! {
                biased;
                () = stop.notified() => return Ok(()),
                () = std::future::ready(()) => {}
            }
        }
        let (next, retry_at) = {
            let pending = receipts.pending.lock().expect("hook Receipt queue");
            let now = Instant::now();
            (
                pending
                    .iter()
                    .enumerate()
                    .find(|(_, item)| item.retry_at <= now)
                    .map(|(index, item)| (index, item.request.clone())),
                pending.iter().map(|item| item.retry_at).min(),
            )
        };
        let Some((index, request)) = next else {
            tokio::select! {
                biased;
                () = stop.notified() => return Ok(()),
                () = receipts.ready.notified() => {}
                () = async {
                    match retry_at {
                        Some(at) => sleep_until(at).await,
                        None => pending().await,
                    }
                } => {}
            }
            continue;
        };
        #[cfg(unix)]
        let command_id = request.command_id.clone();
        let outcome = submit(request).await;
        let rejected = match outcome {
            Err(error @ ClientError::RunRejected(_))
                if error.code() == "ledger_event_kind_unavailable" =>
            {
                receipts.pending.lock().expect("hook Receipt queue")[index].defer(Instant::now());
                continue;
            }
            Err(error)
                if delivery_refused(&error)
                    || (matches!(error, ClientError::RunRejected(_))
                        && matches!(
                            error.code(),
                            "delivery_receipt_evidence_invalid" | "ledger_command_conflict"
                        )) =>
            {
                eprintln!("Hook receipt rejected: {error}");
                true
            }
            result => {
                result?;
                false
            }
        };
        #[cfg(unix)]
        if let Some(store) = receipts.store.lock().expect("hook Receipt store").as_ref() {
            store
                .settle(&command_id, rejected)
                .map_err(receipt_store_error)?;
        }
        #[cfg(not(unix))]
        let _ = rejected;
        receipts
            .pending
            .lock()
            .expect("hook Receipt queue")
            .remove(index);
        receipts.settled.notify_one();
    }
}

async fn drain_connection(
    delivery: impl Future<Output = Result<(), ClientError>>,
    receipts: impl Future<Output = Result<(), ClientError>>,
    renew: impl Future<Output = ClientError>,
) -> Result<(), ClientError> {
    let reports = async {
        let (delivery, receipts) = tokio::join!(delivery, receipts);
        delivery.and(receipts)
    };
    tokio::pin!(reports);
    tokio::select! {
        biased;
        result = &mut reports => result,
        error = renew => reports.await.and(Err(error)),
    }
}

async fn finish_delivery_interruption<S>(
    reason: Result<(), ClientError>,
    completed: Option<Result<(), ClientError>>,
    delivery: impl Future<Output = Result<(), ClientError>>,
    subscription: S,
) -> ConnectionEnd {
    // During shutdown the current generation must remain valid until the
    // in-flight handler finishes recording its outcome.
    let mut subscription = Some(subscription);
    if reason.is_err() {
        drop(subscription.take());
    }
    let completed = match completed {
        Some(result) => result,
        None => delivery.await,
    };
    drop(subscription);
    if reason.is_ok() {
        return ConnectionEnd::Stopped(completed);
    }
    ConnectionEnd::from_result(interrupted_delivery_result(reason, completed))
}

enum ConnectionEnd {
    Stopped(Result<(), ClientError>),
    Disconnected(ClientError),
}

impl ConnectionEnd {
    fn from_result(result: Result<(), ClientError>) -> Self {
        match result {
            Ok(()) => Self::Stopped(Ok(())),
            Err(error) => Self::Disconnected(error),
        }
    }
}

// Hold one next offer. After an overflow deferral, probe the stream before
// giving the handler a turn. A ready EOF closes the gate first. A further
// offer stays in the overflow slot until its deferral has been reported.
async fn supervise_delivery<F: Future<Output = Result<(), ClientError>>>(
    mut receive: impl AsyncFnMut() -> Result<Option<Delivery>, ClientError>,
    mut defer_overflow: impl FnMut(Delivery) -> F,
    stop: impl Future<Output = Result<(), ClientError>>,
    mut delivery: Pin<&mut impl Future<Output = Result<(), ClientError>>>,
    input: &DeliveryInputGate,
    queued: &mut Option<Delivery>,
) -> DeliveryStep<F> {
    tokio::pin!(stop);
    let mut completed = None;
    let mut overflow = None;
    let mut capacity_report = None;
    let interrupted = loop {
        if let Some(offer) = overflow.take() {
            let mut report = Box::pin(defer_overflow(offer));
            let mut started = false;
            let result = tokio::select! {
                biased;
                result = &mut stop => {
                    if started && result.is_ok() {
                        capacity_report = Some(report);
                    }
                    break result;
                }
                result = poll_fn(|cx| {
                    started = true;
                    report.as_mut().poll(cx)
                }) => result,
            };
            if let Err(error) = result {
                break Err(error);
            }
            if let Some(result) = completed {
                return DeliveryStep::Completed(result);
            }

            let next = receive();
            tokio::pin!(next);
            let next = tokio::select! {
                biased;
                result = &mut stop => break result,
                next = poll_fn(|cx| Poll::Ready(next.as_mut().poll(cx))) => next,
            };
            match next {
                Poll::Ready(Ok(Some(offer))) => overflow = Some(offer),
                Poll::Ready(Ok(None)) => break Err(ClientError::Unavailable),
                Poll::Ready(Err(error)) => break Err(error),
                Poll::Pending => {}
            }
            if let Poll::Ready(result) = poll_fn(|cx| Poll::Ready(delivery.as_mut().poll(cx))).await
            {
                if overflow.is_none() {
                    return DeliveryStep::Completed(result);
                }
                completed = Some(result);
            }
            continue;
        }

        tokio::select! {
            biased;
            result = &mut stop => break result,
            next = receive() => match next {
                Ok(Some(offer)) if queued.is_none() => *queued = Some(offer),
                Ok(Some(offer)) => overflow = Some(offer),
                Ok(None) => break Err(ClientError::Unavailable),
                Err(error) => break Err(error),
            },
            result = delivery.as_mut() => return DeliveryStep::Completed(result),
        }
    };
    input.close();
    DeliveryStep::Interrupted {
        reason: interrupted,
        completed,
        capacity_report,
    }
}

fn interrupted_delivery_result(
    interruption: Result<(), ClientError>,
    completed: Result<(), ClientError>,
) -> Result<(), ClientError> {
    if interruption.is_err_and(should_reconnect)
        && completed.is_err_and(|error| !should_reconnect(error) && !delivery_refused(&error))
    {
        return completed;
    }
    interruption
}

enum DeliveryStep<F> {
    Completed(Result<(), ClientError>),
    Interrupted {
        reason: Result<(), ClientError>,
        completed: Option<Result<(), ClientError>>,
        capacity_report: Option<Pin<Box<F>>>,
    },
}

fn should_reconnect(failure: ClientError) -> bool {
    // This starts a new connection. It never retries the original Delivery RPC.
    failure.retry_safe()
        || failure == ClientError::OutcomeUnknown
        || failure.code() == "worker_delivery_connection_expired"
}

pub(super) fn next_retry_delay(delay: Duration, maximum: Duration) -> Duration {
    delay.saturating_mul(2).min(maximum)
}

fn reconnect_wait(delay: Duration, maximum: Duration) -> Duration {
    let room_ms = (maximum - delay).min(delay).as_millis() as u64;
    let jitter = RandomState::new().hash_one(()) % room_ms.saturating_add(1);
    delay.saturating_add(Duration::from_millis(jitter))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reader_gate_defers_one_receipt_with_a_bounded_backoff() {
        let deferred = &mut PendingHookReceipt::new(RecordDeliveryReceiptRequest::default());
        let ready = PendingHookReceipt::new(RecordDeliveryReceiptRequest::default());
        let mut now = Instant::now();
        for delay in [250, 500, 1000, 2000, 4000, 5000, 5000] {
            deferred.defer(now);
            assert_eq!(deferred.retry_at, now + Duration::from_millis(delay));
            assert!(ready.retry_at <= now);
            now = deferred.retry_at;
        }
    }

    #[tokio::test]
    async fn a_full_hook_receipt_queue_pauses_intake_until_a_receipt_settles() {
        let slot = HookReceiptQueue::default();
        for id in 0..MAX_PENDING_RECEIPTS {
            slot.push(RecordDeliveryReceiptRequest {
                command_id: id.to_string(),
                ..Default::default()
            });
        }
        let (received, mut observed) = tokio::sync::oneshot::channel();
        let mut received = Some(received);
        let intake = slot.collect(
            async || {
                if let Some(received) = received.take() {
                    received.send(()).unwrap();
                    return Ok(RecordDeliveryReceiptRequest {
                        command_id: "next".into(),
                        ..Default::default()
                    }
                    .into());
                }
                pending().await
            },
            Duration::from_millis(1),
        );
        tokio::pin!(intake);
        tokio::select! {
            biased;
            result = &mut intake => panic!("intake stopped: {result:?}"),
            () = std::future::ready(()) => {}
        }
        assert_eq!(
            observed.try_recv(),
            Err(tokio::sync::oneshot::error::TryRecvError::Empty)
        );

        slot.pending.lock().unwrap().pop_front().unwrap();
        slot.settled.notify_one();
        tokio::select! {
            biased;
            result = &mut intake => panic!("intake stopped: {result:?}"),
            result = &mut observed => result.unwrap(),
            () = std::future::ready(()) => panic!("intake did not resume"),
        }
        let pending = slot.pending.lock().unwrap();
        assert_eq!(pending.len(), MAX_PENDING_RECEIPTS);
        assert_eq!(pending.back().unwrap().request.command_id, "next");
    }

    fn handoff_gate() -> DeliveryInputGate {
        DeliveryInputGate::for_offer(
            &Delivery {
                delivery_id: "first".into(),
                action: azami_client::DeliveryAction::HandOff.into(),
                ..Delivery::default()
            },
            "generation",
        )
    }

    #[test]
    fn retry_delay_doubles_until_the_cap_and_saturates() {
        let maximum = Duration::from_millis(250);
        let mut delay = Duration::from_millis(100);
        for expected in [200, 250, 250] {
            delay = next_retry_delay(delay, maximum);
            assert_eq!(delay, Duration::from_millis(expected));
        }
        assert_eq!(
            next_retry_delay(Duration::MAX / 2 + Duration::from_nanos(1), Duration::MAX),
            Duration::MAX,
        );
    }

    #[test]
    fn reconnect_jitter_stays_within_the_current_delay_and_cap() {
        let maximum = Duration::from_millis(250);
        for millis in [100, 200, 250] {
            let delay = Duration::from_millis(millis);
            let upper = delay.saturating_mul(2).min(maximum);
            assert!((delay..=upper).contains(&reconnect_wait(delay, maximum)));
        }
        assert_eq!(reconnect_wait(maximum, maximum), maximum);
    }

    #[tokio::test]
    async fn shutdown_reports_a_retained_receipt_without_waiting_for_connection() {
        use tokio::{net::TcpListener, sync::oneshot, time::timeout};

        // Leave the local endpoint open without answering the Worker handshake.
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let client = Client::new(
            &format!("http://{}", listener.local_addr().unwrap()),
            30_000,
            azami_client::Credential::Worker("fixture-worker".into()),
        )
        .unwrap();
        let timing = azami_config::WorkerDeployment::default().resolve().unwrap();

        for delivery_id in [Some("retained-delivery"), None] {
            let (request_stop, stop) = oneshot::channel();
            let mut request_stop = Some(request_stop);
            let mut diagnostics = Vec::new();
            let run = run_connection_inner(
                &client,
                timing,
                None,
                async { stop.await.unwrap() },
                |_| panic!("the handshake must not complete"),
                async |_, _, _| panic!("shutdown must not send input"),
                (
                    true,
                    async || {
                        let Some(request_stop) = request_stop.take() else {
                            return pending().await;
                        };
                        request_stop.send(()).unwrap();
                        match delivery_id {
                            Some(delivery_id) => Ok(RecordDeliveryReceiptRequest {
                                receipt: azami_client::DeliveryReceipt {
                                    delivery_id: delivery_id.into(),
                                    ..Default::default()
                                }
                                .into(),
                                ..Default::default()
                            }
                            .into()),
                            None => pending().await,
                        }
                    },
                    |diagnostic| diagnostics.push(diagnostic),
                    HookReceiptQueue::default(),
                ),
            );
            assert_eq!(timeout(Duration::from_secs(2), run).await, Ok(Ok(())));
            assert_eq!(
                diagnostics,
                delivery_id
                    .map(|id| UnconfirmedHookReceipt {
                        delivery_id: id.into(),
                        saved_locally: false,
                    })
                    .into_iter()
                    .collect::<Vec<_>>()
            );
        }
    }

    #[tokio::test]
    async fn a_transient_hook_accept_error_does_not_stop_receipt_intake() {
        let slot = HookReceiptQueue::default();
        let expected = RecordDeliveryReceiptRequest {
            command_id: "hook-turn-started:after-accept-error".into(),
            ..Default::default()
        };
        let mut inputs = [Err(ClientError::Unavailable), Ok(expected.clone())].into_iter();
        let intake = slot.collect(
            async || match inputs.next() {
                Some(input) => input.map(ReceiptIntake::from),
                None => pending().await,
            },
            Duration::ZERO,
        );
        let result = tokio::select! {
            result = intake => result.map(|()| None),
            () = slot.ready.notified() => Ok(slot.pending.lock().unwrap().front().map(|item| item.request.clone())),
        };
        assert_eq!(result, Ok(Some(expected)));

        let stopped = slot.collect(
            async || Err(ClientError::InvalidConfiguration),
            Duration::ZERO,
        );
        assert_eq!(stopped.await, Err(ClientError::InvalidConfiguration));
    }

    #[tokio::test]
    async fn an_unacknowledged_hook_receipt_is_retried_without_another_socket_read() {
        let stop = tokio::sync::Notify::new();
        let request = RecordDeliveryReceiptRequest {
            command_id: "hook-turn-started:delivery".into(),
            ..Default::default()
        };
        let slot = HookReceiptQueue::default();
        let mut local_report = Some(request.clone());
        let intake = slot.collect(
            async || match local_report.take() {
                Some(request) => Ok(request.into()),
                None => pending().await,
            },
            Duration::ZERO,
        );
        let reconnect = async {
            let failed = forward_receipts(&stop, &slot, async |submitted| {
                assert_eq!(submitted, request);
                Err(ClientError::Unavailable)
            })
            .await;
            assert_eq!(failed, Err(ClientError::Unavailable));

            // A later subscription can also disappear while the RPC is
            // outstanding, leaving the same request for the next connection.
            {
                let (submitted, started) = tokio::sync::oneshot::channel();
                let mut submitted = Some(submitted);
                let losing_ack = forward_receipts(&stop, &slot, async |candidate| {
                    assert_eq!(candidate, request);
                    submitted.take().unwrap().send(()).unwrap();
                    pending().await
                });
                tokio::select! {
                    result = losing_ack => panic!("Receipt completed before EOF: {result:?}"),
                    result = started => result.unwrap(),
                }
            }

            let recovered = forward_receipts(&stop, &slot, async |submitted| {
                assert_eq!(submitted, request);
                stop.notify_one();
                Ok(())
            })
            .await;
            assert_eq!(recovered, Ok(()));
        };
        tokio::select! {
            biased;
            () = reconnect => {}
            result = intake => panic!("socket intake stopped: {result:?}"),
        }
    }

    #[tokio::test]
    async fn a_reader_gate_holds_the_receipt_for_retry() {
        let (worker, server) = crate::delivery::tests::connect_fixture_worker(vec![
            (
                "/azami.v1.WorkerService/RecordDeliveryReceipt",
                "400 Bad Request",
                "application/json",
                br#"{"code":"failed_precondition","message":"delivery_receipt_evidence_invalid"}"#
                    .to_vec(),
            ),
            (
                "/azami.v1.WorkerService/RecordDeliveryReceipt",
                "409 Conflict",
                "application/json",
                br#"{"code":"already_exists","message":"ledger_command_conflict"}"#.to_vec(),
            ),
            (
                "/azami.v1.WorkerService/RecordDeliveryReceipt",
                "400 Bad Request",
                "application/json",
                br#"{"code":"failed_precondition","message":"ledger_event_kind_unavailable"}"#
                    .to_vec(),
            ),
            (
                "/azami.v1.WorkerService/RecordDeliveryReceipt",
                "200 OK",
                "application/proto",
                b"\x0a\x08recorded".to_vec(),
            ),
            (
                "/azami.v1.WorkerService/RecordDeliveryReceipt",
                "200 OK",
                "application/proto",
                b"\x0a\x07retried".to_vec(),
            ),
        ])
        .await;
        use azami_client::{DeliveryReceipt, ReceiptSource, ReceiptStage};
        let stop = tokio::sync::Notify::new();
        let mut offers = [
            "wrong-session",
            "conflicting-replay",
            "old-reader",
            "right-session",
        ]
        .into_iter();
        let slot = HookReceiptQueue::default();
        let intake = slot.collect(
            async || {
                let Some(id) = offers.next() else {
                    return pending().await;
                };
                Ok(RecordDeliveryReceiptRequest {
                    command_id: id.into(),
                    receipt: DeliveryReceipt {
                        delivery_id: id.into(),
                        stage: ReceiptStage::TurnStarted.into(),
                        source: ReceiptSource::AgentHook.into(),
                        ..Default::default()
                    }
                    .into(),
                    ..Default::default()
                }
                .into())
            },
            Duration::ZERO,
        );
        let submit = forward_receipts(&stop, &slot, async |request| {
            let id = request.command_id.clone();
            let event = worker.record_delivery_receipt(request).await?;
            match event.as_str() {
                "recorded" => assert_eq!(id, "right-session"),
                "retried" => {
                    assert_eq!(id, "old-reader");
                    stop.notify_one();
                }
                _ => panic!("unexpected fixture event: {event}"),
            }
            Ok(())
        });
        tokio::select! {
            biased;
            result = submit => result.unwrap(),
            result = intake => panic!("socket intake stopped: {result:?}"),
        }
        server.await.unwrap();
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn shutdown_leaves_saved_hook_receipts_for_the_replacement_worker() {
        use azami_client::{DeliveryHookEvidence, DeliveryReceipt, ReceiptSource, ReceiptStage};

        let root = tempfile::tempdir().unwrap();
        let mut store = ReceiptStore::open(root.path(), "http://127.0.0.1:7420").unwrap();
        store.select_node("worker").unwrap();
        let request = RecordDeliveryReceiptRequest {
            command_id: "hook-turn-started:pending".into(),
            receipt: DeliveryReceipt {
                delivery_id: "pending".into(),
                stage: ReceiptStage::TurnStarted.into(),
                source: ReceiptSource::AgentHook.into(),
                ..Default::default()
            }
            .into(),
            hook_evidence: DeliveryHookEvidence {
                session_id: "fixture".into(),
                token_digest: vec![3; 32],
                ..Default::default()
            }
            .into(),
            ..Default::default()
        };
        store.save(&request).unwrap();
        let receipts = HookReceiptQueue::from_store(store).unwrap();
        let stop = Notify::new();
        stop.notify_one();
        forward_receipts(&stop, &receipts, async |_| {
            panic!("shutdown must leave saved receipts for the replacement Worker")
        })
        .await
        .unwrap();
        assert!(
            receipts
                .shutdown_diagnostic()
                .unwrap()
                .to_string()
                .contains("saved locally for retry by the replacement Worker")
        );
        drop(receipts);
        let reopened = ReceiptStore::open(root.path(), "http://127.0.0.1:7420").unwrap();
        assert_eq!(reopened.load().unwrap(), [request]);
    }

    #[tokio::test]
    async fn losing_heartbeat_during_shutdown_still_waits_for_started_reports() {
        let (failed, failed_rx) = tokio::sync::oneshot::channel();
        let deliver = async {
            failed_rx.await.unwrap();
            Err(ClientError::OutcomeUnknown)
        };
        let renew = async {
            failed.send(()).unwrap();
            ClientError::Unavailable
        };
        let result = drain_connection(deliver, std::future::ready(Ok(())), renew).await;
        assert_eq!(result, Err(ClientError::OutcomeUnknown));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn shutdown_keeps_heartbeat_and_drains_the_in_flight_hook_receipt() {
        use crate::hook_receipts::{Listener, forward};
        use azami_message::DeliveryFrame;
        use tokio::sync::{Notify, oneshot};

        for result in [Ok(()), Err(ClientError::OutcomeUnknown)] {
            // Leave room for the socket name under macOS's longer temporary paths.
            let root = std::env::temp_dir().join(format!(
                "azd-{:x}-{:x}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            let path = root.join("hooks/receipt.sock");
            {
                let listener = Listener::bind(&path).unwrap();
                let prompt = DeliveryFrame::new("delivery", &"a".repeat(64))
                    .unwrap()
                    .append_to("prompt");
                forward(&path, "session", &prompt).await;

                let stopping = Notify::new();
                let (started, started_rx) = oneshot::channel();
                let (release, release_rx) = oneshot::channel();
                let (heartbeat, heartbeat_rx) = oneshot::channel();
                let mut started = Some(started);
                let mut release_rx = Some(release_rx);
                let slot = HookReceiptQueue::default();
                slot.push(listener.receive(Duration::from_secs(1)).await.unwrap());
                let drain = forward_receipts(
                    &stopping,
                    &slot,
                    async |request: RecordDeliveryReceiptRequest| {
                        assert_eq!(request.receipt.as_option().unwrap().delivery_id, "delivery");
                        started.take().unwrap().send(()).unwrap();
                        release_rx.take().unwrap().await.unwrap()
                    },
                );
                tokio::pin!(drain, started_rx);
                tokio::select! {
                    result = &mut drain => panic!("hook receipt ended before shutdown: {result:?}"),
                    result = &mut started_rx => result.unwrap(),
                }
                stopping.notify_one();
                let renew = async {
                    heartbeat.send(()).unwrap();
                    pending::<ClientError>().await
                };
                let drained = drain_connection(std::future::ready(Ok(())), drain, renew);
                let release_after_heartbeat = async {
                    heartbeat_rx.await.unwrap();
                    release.send(result).unwrap();
                };
                let (drained, ()) = tokio::join!(drained, release_after_heartbeat);
                assert_eq!(drained, result);
                assert_eq!(
                    slot.shutdown_diagnostic(),
                    result.err().map(|_| UnconfirmedHookReceipt {
                        delivery_id: "delivery".into(),
                        saved_locally: false,
                    })
                );
            }
            std::fs::remove_file(root.join("hooks/receipt.lock")).unwrap();
            std::fs::remove_dir(root.join("hooks")).unwrap();
            std::fs::remove_dir(root).unwrap();
        }
    }

    #[tokio::test]
    async fn graceful_shutdown_drains_the_delivery_report_with_its_subscription_live() {
        use std::cell::Cell;

        struct Subscription<'a>(&'a Cell<bool>);
        impl Drop for Subscription<'_> {
            fn drop(&mut self) {
                self.0.set(false);
            }
        }

        let live = Cell::new(true);
        let result = finish_delivery_interruption(
            Ok(()),
            None,
            async {
                assert!(live.get());
                Err(ClientError::OutcomeUnknown)
            },
            Subscription(&live),
        )
        .await;
        assert!(matches!(
            result,
            ConnectionEnd::Stopped(Err(ClientError::OutcomeUnknown))
        ));
        assert!(!live.get());
    }

    #[tokio::test]
    async fn eof_wins_before_ready_input_and_keeps_the_next_offer_pending() {
        let gate = handoff_gate();
        let mut queued = None;
        let mut incoming = Some(Delivery {
            delivery_id: "next".into(),
            ..Delivery::default()
        });
        let attempt = async {
            panic!("an available EOF must close the gate before polling input");
        };
        tokio::pin!(attempt);
        let outcome = supervise_delivery(
            async || Ok(incoming.take()),
            async |_| panic!("no offer overflows"),
            pending(),
            attempt.as_mut(),
            &gate,
            &mut queued,
        )
        .await;
        assert!(matches!(
            outcome,
            DeliveryStep::Interrupted {
                reason: Err(ClientError::Unavailable),
                completed: None,
                ..
            }
        ));
        assert!(!gate.is_open());
        assert_eq!(queued.unwrap().delivery_id, "next");
    }
    #[tokio::test]
    async fn ready_eof_closes_input_and_preserves_a_ready_terminal_refusal() {
        let gate = handoff_gate();
        let mut queued = None;
        let attempt = async {
            assert!(!gate.is_open());
            Err(ClientError::ProtocolIncompatible)
        };
        tokio::pin!(attempt);
        let outcome = supervise_delivery(
            async || Ok(None),
            async |_| panic!("no offer overflows"),
            pending(),
            attempt.as_mut(),
            &gate,
            &mut queued,
        )
        .await;
        let DeliveryStep::Interrupted {
            reason: interruption,
            completed: None,
            ..
        } = outcome
        else {
            panic!("EOF must be processed before the ready handler");
        };
        assert_eq!(interruption, Err(ClientError::Unavailable));
        let error = interrupted_delivery_result(interruption, attempt.await).unwrap_err();
        assert_eq!(error, ClientError::ProtocolIncompatible);
        assert!(!error.retry_safe());
    }

    #[tokio::test]
    async fn shutdown_during_capacity_report_ends_the_connection_after_delivery_completion() {
        let stopping = std::cell::Cell::new(false);
        let overflows = std::cell::Cell::new(0);
        let gate = handoff_gate();
        let mut queued = Some(Delivery::default());
        let delivery = std::future::ready(Ok(()));
        tokio::pin!(delivery);
        let stop = poll_fn(|_| {
            if stopping.get() {
                Poll::Ready(Ok(()))
            } else {
                Poll::Pending
            }
        });
        let outcome = supervise_delivery(
            async || Ok(Some(Delivery::default())),
            async |_| {
                overflows.set(overflows.get() + 1);
                if overflows.get() == 1 {
                    return Ok(());
                }
                poll_fn(|cx| {
                    if stopping.replace(true) {
                        return Poll::Ready(Err(ClientError::OutcomeUnknown));
                    }
                    cx.waker().wake_by_ref();
                    Poll::Pending
                })
                .await
            },
            stop,
            delivery.as_mut(),
            &gate,
            &mut queued,
        )
        .await;

        let DeliveryStep::Interrupted {
            reason: Ok(()),
            completed: Some(Ok(())),
            capacity_report: Some(report),
        } = outcome
        else {
            panic!("shutdown should preserve the in-flight capacity report");
        };
        assert!(!gate.is_open());
        assert_eq!(report.await, Err(ClientError::OutcomeUnknown));
    }

    #[tokio::test]
    async fn a_delivery_local_begin_refusal_does_not_override_eof() {
        let (worker, server) = crate::delivery::tests::connect_fixture_worker(vec![(
            "/azami.v1.WorkerService/BeginDeliveryInput",
            "400 Bad Request",
            "application/json",
            br#"{"code":"failed_precondition","message":"delivery_destination_changed"}"#.to_vec(),
        )])
        .await;
        let refusal = worker
            .begin_delivery_input("delivery", "session", "bind")
            .await
            .unwrap_err();
        assert!(delivery_refused(&refusal));
        let result = interrupted_delivery_result(Err(ClientError::Unavailable), Err(refusal));
        assert_eq!(result, Err(ClientError::Unavailable));
        server.await.unwrap();
    }

    #[tokio::test]
    async fn a_lost_begin_response_allows_reconnect_without_retrying_admission() {
        let gate = handoff_gate();
        let mut queued = None;
        let attempt = async {
            assert!(!gate.is_open());
            Err(ClientError::OutcomeUnknown)
        };
        tokio::pin!(attempt);
        let outcome = supervise_delivery(
            async || Ok(None),
            async |_| panic!("no offer overflows"),
            pending(),
            attempt.as_mut(),
            &gate,
            &mut queued,
        )
        .await;
        let DeliveryStep::Interrupted {
            reason,
            completed: None,
            ..
        } = outcome
        else {
            panic!("EOF must close the gate before draining the lost response");
        };
        assert!(!ClientError::OutcomeUnknown.retry_safe());
        assert!(should_reconnect(ClientError::OutcomeUnknown));
        let failure = interrupted_delivery_result(reason, attempt.await).unwrap_err();
        assert!(should_reconnect(failure));
        assert!(!gate.is_open());
    }

    #[tokio::test]
    async fn expired_bind_and_receipt_reconnect_without_repeating_either_rpc() {
        use azami_client::{BindDeliverySessionRequest, RecordDeliveryReceiptRequest};

        let response_for = |path| {
            (
                path,
                "400 Bad Request",
                "application/json",
                br#"{"code":"failed_precondition","message":"worker_delivery_connection_expired"}"#
                    .to_vec(),
            )
        };
        let (worker, server) = crate::delivery::tests::connect_fixture_worker(vec![
            response_for("/azami.v1.WorkerService/BindDeliverySession"),
            response_for("/azami.v1.WorkerService/RecordDeliveryReceipt"),
        ])
        .await;
        for failure in [
            worker
                .bind_delivery_session(BindDeliverySessionRequest::default())
                .await
                .unwrap_err(),
            worker
                .record_delivery_receipt(RecordDeliveryReceiptRequest::default())
                .await
                .unwrap_err(),
        ] {
            assert_eq!(failure.code(), "worker_delivery_connection_expired");
            assert!(!failure.retry_safe());
            assert!(should_reconnect(failure));
        }
        server.await.unwrap();
    }

    #[tokio::test]
    async fn an_expired_capacity_report_reconnects_without_retrying_delivery() {
        let (worker, server) = crate::delivery::tests::connect_fixture_worker(vec![(
            "/azami.v1.WorkerService/ReportDeliveryDeferral",
            "400 Bad Request",
            "application/json",
            br#"{"code":"failed_precondition","message":"worker_delivery_connection_expired"}"#
                .to_vec(),
        )])
        .await;
        let gate = handoff_gate();
        let mut queued = Some(Delivery {
            delivery_id: "second".into(),
            ..Delivery::default()
        });
        let attempt = poll_fn(|_| {
            if gate.is_open() {
                Poll::Pending
            } else {
                Poll::Ready(Ok(()))
            }
        });
        tokio::pin!(attempt);
        let outcome = supervise_delivery(
            async || {
                Ok(Some(Delivery {
                    delivery_id: "third".into(),
                    expected_session_id: "session".into(),
                    action: azami_client::DeliveryAction::HandOff.into(),
                    ..Delivery::default()
                }))
            },
            async |offer| defer_capacity_offer(&worker, offer).await,
            pending(),
            attempt.as_mut(),
            &gate,
            &mut queued,
        )
        .await;
        let DeliveryStep::Interrupted {
            reason: interruption,
            completed: None,
            ..
        } = outcome
        else {
            panic!("generation loss must close the input gate");
        };
        let error = interrupted_delivery_result(interruption, attempt.await).unwrap_err();
        assert!(!error.retry_safe());
        assert!(should_reconnect(error));
        server.await.unwrap();
    }

    #[tokio::test]
    async fn eof_after_the_last_overflow_closes_the_gate_before_input_can_start() {
        let gate = handoff_gate();
        let mut queued = Some(Delivery::default());
        let mut last = Some(Delivery {
            delivery_id: "last".into(),
            ..Delivery::default()
        });
        let attempt = async {
            panic!("the queued EOF must win over an already-ready input handler");
        };
        tokio::pin!(attempt);
        let outcome = supervise_delivery(
            async || Ok(last.take()),
            async |offer: Delivery| {
                assert_eq!(offer.delivery_id, "last");
                Ok(())
            },
            pending(),
            attempt.as_mut(),
            &gate,
            &mut queued,
        )
        .await;
        assert!(matches!(
            outcome,
            DeliveryStep::Interrupted {
                reason: Err(ClientError::Unavailable),
                completed: None,
                ..
            }
        ));
        assert!(!gate.is_open());
    }

    #[tokio::test]
    async fn eof_during_capacity_reporting_closes_before_polling_the_handler_again() {
        let gate = handoff_gate();
        let mut queued = Some(Delivery::default());
        let eof = std::cell::Cell::new(false);
        let attempt = poll_fn(|_| {
            assert!(
                !eof.get(),
                "EOF must close the gate before another input poll"
            );
            Poll::Pending::<Result<(), ClientError>>
        });
        tokio::pin!(attempt);
        let outcome = supervise_delivery(
            async || Ok((!eof.get()).then(Delivery::default)),
            async |_| {
                eof.set(true);
                Ok(())
            },
            pending(),
            attempt.as_mut(),
            &gate,
            &mut queued,
        )
        .await;
        assert!(matches!(
            outcome,
            DeliveryStep::Interrupted {
                reason: Err(ClientError::Unavailable),
                completed: None,
                ..
            }
        ));
        assert!(!gate.is_open());
    }

    #[tokio::test]
    async fn sustained_offers_cannot_starve_the_current_delivery() {
        let gate = handoff_gate();
        let mut queued = None;
        let mut next_id = 2;
        let deferrals = std::cell::RefCell::new(Vec::new());
        let mut polls = 0;
        let attempt = poll_fn(|_| {
            assert!(gate.is_open());
            polls += 1;
            match polls {
                1 => Poll::Pending,
                2 => Poll::Ready(Ok(())),
                _ => panic!("a completed delivery must not be polled again"),
            }
        });
        tokio::pin!(attempt);
        let outcome = supervise_delivery(
            async || {
                assert!(next_id <= 5, "offer traffic starved the current delivery");
                let id = next_id;
                next_id += 1;
                Ok(Some(Delivery {
                    delivery_id: id.to_string(),
                    ..Delivery::default()
                }))
            },
            async |offer: Delivery| {
                deferrals.borrow_mut().push(offer.delivery_id);
                Ok(())
            },
            pending(),
            attempt.as_mut(),
            &gate,
            &mut queued,
        )
        .await;
        assert!(matches!(outcome, DeliveryStep::Completed(Ok(()))));
        assert_eq!(deferrals.into_inner(), ["3", "4", "5"]);
        assert_eq!(queued.take().unwrap().delivery_id, "2");
    }

    #[tokio::test]
    async fn a_third_offer_is_deferred_without_reconnecting_or_losing_the_second() {
        for (status, content_type, body) in [
            (
                "200 OK",
                "application/proto",
                b"\x0a\x08deferral".as_slice(),
            ),
            (
                "400 Bad Request",
                "application/json",
                br#"{"code":"failed_precondition","message":"run_ended"}"#.as_slice(),
            ),
        ] {
            let (worker, server) = crate::delivery::tests::connect_fixture_worker(vec![(
                "/azami.v1.WorkerService/ReportDeliveryDeferral",
                status,
                content_type,
                body.to_vec(),
            )])
            .await;
            exercise_capacity_with_live_subscription(&worker).await;
            server.await.unwrap();
        }
    }

    async fn exercise_capacity_with_live_subscription(worker: &ConnectedWorker) {
        use std::collections::VecDeque;

        let gate = handoff_gate();
        let mut queued = None;
        let mut incoming = VecDeque::from(["second", "third"]);
        let attempt = async {
            assert!(gate.is_open());
            Ok(())
        };
        tokio::pin!(attempt);
        let outcome = supervise_delivery(
            async || match incoming.pop_front() {
                Some(id) => Ok(Some(Delivery {
                    delivery_id: id.into(),
                    action: azami_client::DeliveryAction::HandOff.into(),
                    expected_session_id: "session".into(),
                    ..Delivery::default()
                })),
                None => pending().await,
            },
            async |offer| {
                assert_eq!(offer.delivery_id, "third");
                defer_capacity_offer(worker, offer).await
            },
            pending(),
            attempt.as_mut(),
            &gate,
            &mut queued,
        )
        .await;
        assert!(matches!(outcome, DeliveryStep::Completed(Ok(()))));
        assert!(gate.is_open());
        let second = queued.take().unwrap();
        assert_eq!(second.delivery_id, "second");
        let next_gate = DeliveryInputGate::for_offer(&second, worker.generation());
        let next = async {
            assert!(next_gate.is_open());
            Ok(())
        };
        tokio::pin!(next);
        let next_outcome = supervise_delivery(
            async || pending().await,
            async |_| panic!("no further offer overflows"),
            pending(),
            next.as_mut(),
            &next_gate,
            &mut queued,
        )
        .await;
        assert!(matches!(next_outcome, DeliveryStep::Completed(Ok(()))));
        assert!(queued.is_none());
    }
}
