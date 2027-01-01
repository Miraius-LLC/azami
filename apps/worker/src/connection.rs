//! Outbound transport lifecycle for a Node Worker.

use std::{
    collections::{VecDeque, hash_map::RandomState},
    future::{Future, pending, poll_fn},
    hash::BuildHasher,
    pin::Pin,
    sync::{Arc, Mutex},
    task::Poll,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

#[cfg(unix)]
use crate::hook_receipts::{
    MAX_PENDING_RECEIPTS, ReceiptStore, acknowledge_intake, log_intake_failure, receipt_delivery_id,
};
use crate::{
    delivery::{
        DeliveryInputGate, defer_capacity_offer, defer_unroutable_offer, delivery_refused,
        validate_received_offer,
    },
    diagnostics::{Priority, emit},
    host::{ObservationReports, ObservationSources},
    managed_connection::{self, AdmissionProgress, ManagedConnection},
};
use azami_agent_runtime::AgentCatalog;
use azami_client::{
    Client, ClientError, ConnectedWorker, Delivery, DeliveryAction, DeliveryPurpose,
    DeliverySubscription, RecordDeliveryReceiptRequest, WorkerHandshake, WorkerResources,
};
use azami_config::WorkerTiming;
use azami_plugin::WorkerHost;
use tokio::{
    sync::Notify,
    time::{Instant, MissedTickBehavior, interval_at, sleep, sleep_until},
};

mod direct;

use direct::DirectDeliveries;

/// Value-free transitions for optional foreground presentation.
///
/// Observers run synchronously and must return promptly; they must not alter
/// transport work or propagate optional output errors. Initialized transitions
/// follow subscription opening AND local receipt/observation initialization.
/// InitialWaiting occurs at most once; Interrupted/Restored describe actual
/// connections, not retry attempts. Stopping precedes draining; there is no
/// stopped-completion event. Failed is terminal, including intake/drain errors.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WorkerLifecycle {
    InitialWaiting,
    /// The Server opened a Delivery subscription for this connection.
    Subscribed,
    Connected,
    Interrupted,
    Restored,
    /// The new generation accepted its first current provider snapshot.
    SnapshotAccepted,
    /// The Server acknowledged durable recording of a locally accepted Receipt.
    ReceiptRecorded,
    Stopping,
    Failed,
}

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
    deliver: impl AsyncFnMut(Delivery) -> Result<(), ClientError>,
) -> Result<(), ClientError> {
    run_connection_with_observation_sources(
        client,
        timing,
        ObservationSources {
            terminal: host,
            ..Default::default()
        },
        shutdown,
        on_connected,
        deliver,
    )
    .await
}

/// Run one observation publisher over the optional terminal and native sources.
pub async fn run_connection_with_observation_sources(
    client: &Client,
    timing: WorkerTiming,
    sources: ObservationSources,
    shutdown: impl Future<Output = ()>,
    on_connected: impl FnMut(&ConnectedWorker),
    mut deliver: impl AsyncFnMut(Delivery) -> Result<(), ClientError>,
) -> Result<(), ClientError> {
    run_connection_inner(
        client,
        timing,
        sources,
        shutdown,
        (on_connected, |_| {}),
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
        ObservationSources {
            terminal: host,
            ..Default::default()
        },
        shutdown,
        (on_connected, |_| {}),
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
    receive_receipt: impl AsyncFnMut() -> Result<RecordDeliveryReceiptRequest, ClientError>,
) -> Result<(), ClientError> {
    run_connection_with_worker_and_receipts_observed(
        client,
        timing,
        host,
        (shutdown, |_| {}),
        deliver,
        receive_receipt,
    )
    .await
}

/// Observe lifecycle transitions while supervising in-memory hook Receipts.
pub async fn run_connection_with_worker_and_receipts_observed(
    client: &Client,
    timing: WorkerTiming,
    host: Option<Box<dyn WorkerHost>>,
    (shutdown, observe): (impl Future<Output = ()>, impl Fn(WorkerLifecycle)),
    deliver: impl AsyncFnMut(&ConnectedWorker, &DeliveryInputGate, Delivery) -> Result<(), ClientError>,
    mut receive_receipt: impl AsyncFnMut() -> Result<RecordDeliveryReceiptRequest, ClientError>,
) -> Result<(), ClientError> {
    run_connection_inner(
        client,
        timing,
        ObservationSources {
            terminal: host,
            ..Default::default()
        },
        shutdown,
        (|_| {}, observe),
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
    run_connection_with_persistent_receipts_observed(
        client,
        store,
        timing,
        host,
        (shutdown, |_| {}),
        deliver,
        receive_receipt,
    )
    .await
}

/// Observe lifecycle transitions on the persistent-receipt production path.
#[cfg(unix)]
pub async fn run_connection_with_persistent_receipts_observed(
    client: &Client,
    store: ReceiptStore,
    timing: WorkerTiming,
    host: Option<Box<dyn WorkerHost>>,
    (shutdown, observe): (impl Future<Output = ()>, impl Fn(WorkerLifecycle)),
    deliver: impl AsyncFnMut(&ConnectedWorker, &DeliveryInputGate, Delivery) -> Result<(), ClientError>,
    receive_receipt: impl AsyncFnMut() -> Result<ReceiptIntake, ClientError>,
) -> Result<(), ClientError> {
    run_connection_with_persistent_receipts_and_connect(
        client,
        store,
        timing,
        host,
        (shutdown, observe, |_| {}),
        deliver,
        receive_receipt,
    )
    .await
}

/// Also supply the authenticated generation to volatile prompt-use intake.
#[cfg(unix)]
pub async fn run_connection_with_persistent_receipts_and_connect(
    client: &Client,
    store: ReceiptStore,
    timing: WorkerTiming,
    host: Option<Box<dyn WorkerHost>>,
    (shutdown, observe, on_connected): (
        impl Future<Output = ()>,
        impl Fn(WorkerLifecycle),
        impl FnMut(&ConnectedWorker),
    ),
    deliver: impl AsyncFnMut(&ConnectedWorker, &DeliveryInputGate, Delivery) -> Result<(), ClientError>,
    receive_receipt: impl AsyncFnMut() -> Result<ReceiptIntake, ClientError>,
) -> Result<(), ClientError> {
    let receipts =
        HookReceiptQueue::from_store(store).inspect_err(|_| observe(WorkerLifecycle::Failed))?;
    run_connection_inner(
        client,
        timing,
        ObservationSources {
            terminal: host,
            ..Default::default()
        },
        shutdown,
        (on_connected, observe),
        deliver,
        (true, receive_receipt, log_shutdown_diagnostic, receipts),
    )
    .await
}

/// Maintain a Windows Worker generation and subscribe to owned Messages when its host supports them.
#[cfg(windows)]
pub async fn run_foreground_worker(
    client: &Client,
    timing: WorkerTiming,
    host: Option<Box<dyn WorkerHost>>,
    shutdown: impl Future<Output = ()>,
    (observe, on_connected): (impl Fn(WorkerLifecycle), impl FnMut(&ConnectedWorker)),
) -> Result<(), ClientError> {
    let stop = async {
        shutdown.await;
        observe(WorkerLifecycle::Stopping);
    };
    let owned_messages = host
        .as_ref()
        .is_some_and(|host| host.supports_owned_observations());
    let client = if owned_messages {
        client
            .clone()
            .with_delivery_offers()
            .with_direct_delivery()
            .with_owned_message_delivery(true)
    } else {
        client.clone()
    };
    let result = run_connections(
        &client,
        timing,
        ObservationSources {
            terminal: host,
            ..Default::default()
        },
        stop,
        (on_connected, &observe),
        async |_, _, _| Err(ClientError::ProtocolIncompatible),
        (false, &HookReceiptQueue::default(), None, !owned_messages),
    )
    .await;
    if result.is_err() {
        observe(WorkerLifecycle::Failed);
    }
    result
}

/// Run the managed delivery child. Its host owns durable receipt intake.
pub async fn run_managed_connection(
    client: &Client,
    timing: WorkerTiming,
    host: Box<dyn WorkerHost>,
    (shutdown, observe): (impl Future<Output = ()>, impl Fn(WorkerLifecycle)),
    deliver: impl AsyncFnMut(&ConnectedWorker, &DeliveryInputGate, Delivery) -> Result<(), ClientError>,
    control: ManagedConnection,
) -> Result<(), ClientError> {
    run_connections(
        client,
        timing,
        ObservationSources {
            terminal: Some(host),
            ..Default::default()
        },
        shutdown,
        (|_| {}, observe),
        deliver,
        (true, &HookReceiptQueue::default(), Some(control), false),
    )
    .await
}

async fn run_connection_inner(
    client: &Client,
    timing: WorkerTiming,
    sources: ObservationSources,
    shutdown: impl Future<Output = ()>,
    (on_connected, observe): (impl FnMut(&ConnectedWorker), impl Fn(WorkerLifecycle)),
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
        observe(WorkerLifecycle::Stopping);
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
            client, timing, sources, shutdown, (on_connected, &observe), deliver, (input_gate_enabled, &receipts, None, false),
        ) => result,
        result = intake => result,
    };
    if stopping && let Some(diagnostic) = receipts.shutdown_diagnostic() {
        report_shutdown(diagnostic);
    }
    if result.is_err() {
        observe(WorkerLifecycle::Failed);
    }
    result
}

#[derive(serde::Serialize)]
#[serde(tag = "event")]
enum ConnectionEvent {
    #[serde(rename = "worker_connection_lost")]
    Lost { reason: &'static str },
    #[serde(rename = "worker_reconnect_attempt")]
    Attempt {
        attempt: u64,
        backoff_ms: u128,
        prior_reason: &'static str,
    },
    #[serde(rename = "worker_reconnected")]
    Recovered {
        disconnected_ms: u128,
        stages_ms: [Option<u128>; 4],
        prior_reason: Option<&'static str>,
    },
}

fn log_connection_event(event: ConnectionEvent) {
    #[derive(serde::Serialize)]
    struct Record {
        level: &'static str,
        timestamp_unix_ms: Option<u128>,
        #[serde(flatten)]
        event: ConnectionEvent,
    }

    let priority = match event {
        ConnectionEvent::Lost { .. } => Priority::Cause,
        ConnectionEvent::Recovered { .. } => Priority::Important,
        ConnectionEvent::Attempt { .. } => Priority::Routine,
    };
    let record = Record {
        level: "info",
        timestamp_unix_ms: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .ok()
            .map(|elapsed| elapsed.as_millis()),
        event,
    };
    if let Ok(line) = serde_json::to_string(&record) {
        emit(priority, format_args!("{line}"));
    }
}

struct Outage {
    started_at: Instant,
    attempts: u64,
}

async fn run_connections(
    client: &Client,
    timing: WorkerTiming,
    ObservationSources {
        terminal: mut host,
        mut independent,
    }: ObservationSources,
    shutdown: impl Future<Output = ()>,
    (mut on_connected, observe): (impl FnMut(&ConnectedWorker), impl Fn(WorkerLifecycle)),
    mut deliver: impl AsyncFnMut(
        &ConnectedWorker,
        &DeliveryInputGate,
        Delivery,
    ) -> Result<(), ClientError>,
    (input_gate_enabled, receipts, mut control, generation_only): (
        bool,
        &HookReceiptQueue,
        Option<ManagedConnection>,
        bool,
    ),
) -> Result<(), ClientError> {
    #[cfg(not(windows))]
    let _ = generation_only;
    tokio::pin!(shutdown);
    let mut connected_once = false;
    let mut initial_wait_notified = false;
    let mut reports: Option<ObservationReports> = None;
    let mut delay = timing.reconnect_initial_delay;
    let mut outage: Option<Outage> = None;
    let mut prior_reason = None;
    let mut regular_retry: Option<(Instant, Duration)> = None;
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

    let direct_windows = Arc::new(direct::DirectWindows::default());
    #[cfg(unix)]
    let worker_receipt = Arc::new(WorkerReceiptSlot::default());
    let first_input = host
        .as_deref()
        .is_some_and(WorkerHost::supports_first_input);
    loop {
        let mut lifecycle_loss = false;
        let mut early_probe = false;
        let (started, mut stages_ms) = (Instant::now(), [None; 4]);
        let attempt = async {
            let reports_observations = host.is_some() || independent.is_some() || reports.is_some();
            let mut report = report.clone();
            report.recover_ended_terminals =
                cfg!(target_os = "macos") && reports_observations && !connected_once;
            let reports_owned = independent.is_some()
                || host
                    .as_ref()
                    .is_some_and(|host| host.supports_owned_observations())
                || reports
                    .as_ref()
                    .is_some_and(ObservationReports::supports_owned_observations);
            let client = client.clone().with_owned_observations(reports_owned);
            #[cfg(windows)]
            if generation_only {
                return Ok((
                    client
                        .connect_foreground_worker(report.clone(), reports_observations)
                        .await?,
                    None,
                ));
            }
            let worker = if input_gate_enabled {
                let client = if cfg!(unix) && reports_observations {
                    client.with_direct_delivery()
                } else {
                    client
                };
                let client = if first_input {
                    client.with_first_input()
                } else {
                    client
                };
                client
                    .connect_input_worker(report.clone(), reports_observations)
                    .await?
            } else if reports_observations {
                client.connect_observing_worker(report.clone()).await?
            } else {
                client.connect_worker(report.clone()).await?
            };
            stages_ms[0] = Some(started.elapsed().as_millis());
            let subscription = worker.subscribe_deliveries().await?;
            Ok::<_, ClientError>((worker, Some(subscription)))
        };
        let connected = tokio::select! {
            biased;
            () = &mut shutdown => return Ok(()),
            result = async {
                if let Some((started, wait)) = regular_retry {
                    // The endpoint may still be switching. Let the regular
                    // attempt determine whether a refusal is terminal.
                    match tokio::time::timeout(wait.saturating_sub(started.elapsed()), attempt).await {
                        Ok(Ok(connected)) => Ok(connected),
                        Ok(Err(_)) | Err(_) => Err(ClientError::Unavailable),
                    }
                } else {
                    attempt.await
                }
            } => result,
        };
        let failure = match connected {
            Ok((worker, subscription)) => {
                regular_retry = None;
                stages_ms[0].get_or_insert_with(|| started.elapsed().as_millis());
                if subscription.is_some() {
                    stages_ms[1] = Some(started.elapsed().as_millis());
                    observe(WorkerLifecycle::Subscribed);
                }
                #[cfg(unix)]
                receipts.select_node(worker.node_id())?;
                let mut observation_reports = if worker.supports_observations() {
                    if host.is_some() || independent.is_some() {
                        let catalog = AgentCatalog::bundled()
                            .map_err(|_| ClientError::InvalidConfiguration)?;
                        reports = Some(ObservationReports::for_sources(
                            host.take(),
                            independent.take().map(|receiver| (receiver, timing)),
                            worker.generation().into(),
                            Arc::new(catalog),
                        ));
                    }
                    if let Some(producer) = &mut reports {
                        producer.restart(worker.generation().into());
                        #[cfg(target_os = "macos")]
                        if !connected_once {
                            producer.recover_ended_terminals(&worker);
                        }
                    }
                    reports.as_mut()
                } else {
                    None
                };
                if let Some(control) = &control {
                    let initialize = async {
                        control.report(AdmissionProgress::PreparingObservations);
                        let Some(reports) = observation_reports.as_deref_mut() else {
                            control.report(AdmissionProgress::ServerIncompatible);
                            return Err(ClientError::ProtocolIncompatible);
                        };
                        let result = tokio::time::timeout(
                            Duration::from_secs(5),
                            reports.initialize(&worker),
                        )
                        .await
                        .unwrap_or(Err(ClientError::DeadlineExceeded));
                        if result.is_err() {
                            control.report(AdmissionProgress::ObservationSetupFailed);
                        }
                        result?;
                        stages_ms[2] = Some(started.elapsed().as_millis());
                        observe(WorkerLifecycle::SnapshotAccepted);
                        control.allow_input(&worker).await
                    };
                    let ready = tokio::select! {
                        biased;
                        () = &mut shutdown => return Ok(()),
                        result = initialize => result.inspect_err(|error| prior_reason = Some(error.code())),
                    };
                    if let Err(error) = ready {
                        if !should_reconnect(error) {
                            return Err(error);
                        }
                        drop(subscription);
                        tokio::select! {
                            biased;
                            () = &mut shutdown => return Ok(()),
                            () = sleep(delay) => continue,
                        }
                    }
                }
                if let Some(outage) = outage.take() {
                    stages_ms[3] = stages_ms[2].map(|_| started.elapsed().as_millis());
                    log_connection_event(ConnectionEvent::Recovered {
                        disconnected_ms: outage.started_at.elapsed().as_millis(),
                        stages_ms,
                        prior_reason,
                    });
                }
                observe(if connected_once {
                    WorkerLifecycle::Restored
                } else {
                    WorkerLifecycle::Connected
                });
                connected_once = true;
                on_connected(&worker);
                #[cfg(unix)]
                let replay_directory = if let Some(control) = &control {
                    ReceiptStore::replay_directory(
                        &control.receipt_data_directory,
                        &client.origin().to_string(),
                        worker.node_id(),
                    )
                } else {
                    receipts
                        .store
                        .lock()
                        .expect("hook Receipt store")
                        .as_ref()
                        .and_then(|store| store.node_directory().ok())
                };
                #[cfg(not(unix))]
                let replay_directory: Option<std::path::PathBuf> = None;
                let mut renewed = false;
                let result = serve_connection(
                    &worker,
                    subscription,
                    timing,
                    shutdown.as_mut(),
                    &mut renewed,
                    ConnectionDelivery {
                        deliver: &mut deliver,
                        receipt_slot: receipts,
                        #[cfg(unix)]
                        worker_receipt: &worker_receipt,
                        control: control.as_mut(),
                    },
                    (
                        observation_reports,
                        &observe,
                        direct_windows.clone(),
                        replay_directory.as_deref(),
                    ),
                )
                .await;
                #[cfg(any(target_os = "linux", target_os = "macos"))]
                crate::antigravity::retire_notice_worker(&worker);
                if renewed {
                    delay = timing.reconnect_initial_delay;
                }
                match result {
                    ConnectionEnd::Stopped(result) => return result,
                    ConnectionEnd::Disconnected(failure) => {
                        if let Some(control) = &control {
                            control.report(AdmissionProgress::ServerUnavailable);
                        }
                        early_probe = renewed;
                        lifecycle_loss = true;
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
            Err(failure) => {
                if let Some(control) = &control {
                    let incompatible = matches!(failure, ClientError::ProtocolIncompatible)
                        || matches!(failure, ClientError::HandshakeMismatch { .. });
                    control.report(if incompatible {
                        AdmissionProgress::ServerIncompatible
                    } else {
                        AdmissionProgress::ServerUnavailable
                    });
                }
                failure
            }
        };
        if !should_reconnect(failure) {
            return Err(failure);
        }
        if outage.is_some() {
            // Only a just-lost initialized connection creates an interruption.
            // Later failed attempts retain the same outage without new notices.
            if lifecycle_loss {
                observe(WorkerLifecycle::Interrupted);
            }
        } else if !initial_wait_notified {
            observe(WorkerLifecycle::InitialWaiting);
            initial_wait_notified = true;
        }
        let backoff = if let Some((started, wait)) = regular_retry.take() {
            wait.saturating_sub(started.elapsed())
        } else {
            let wait = reconnect_wait(delay, timing.reconnect_max_delay);
            if early_probe {
                // Give a short interruption one earlier chance. If it misses,
                // the regular retry is still due at its original deadline.
                regular_retry = Some((Instant::now(), wait));
                wait / 3
            } else {
                wait
            }
        };
        tokio::select! {
            biased;
            () = &mut shutdown => return Ok(()),
            () = sleep(backoff) => {}
        }
        if let Some(outage) = &mut outage {
            prior_reason = Some(failure.code());
            outage.attempts = outage.attempts.saturating_add(1);
            if outage.attempts.is_power_of_two() {
                log_connection_event(ConnectionEvent::Attempt {
                    attempt: outage.attempts,
                    backoff_ms: backoff.as_millis(),
                    prior_reason: failure.code(),
                });
            }
        }
        if !early_probe {
            delay = next_retry_delay(delay, timing.reconnect_max_delay);
        }
    }
}

struct ConnectionDelivery<'a, D> {
    deliver: &'a mut D,
    receipt_slot: &'a HookReceiptQueue,
    #[cfg(unix)]
    worker_receipt: &'a Arc<WorkerReceiptSlot>,
    control: Option<&'a mut ManagedConnection>,
}

async fn renew_worker<F: Future<Output = Result<(), ClientError>>>(
    heartbeat: Duration,
    delivery_poll: tokio::sync::watch::Receiver<Instant>,
    mut renew: impl FnMut() -> F,
) -> ClientError {
    // A delayed poll can miss a heartbeat without losing the connection.
    // Leave one heartbeat interval beyond a full lease before giving up.
    let poll_timeout = azami_config::worker_lease_timeout(None)
        .max(heartbeat)
        .saturating_add(heartbeat);
    let mut interval = interval_at(Instant::now() + heartbeat, heartbeat);
    interval.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        interval.tick().await;
        if delivery_poll.borrow().elapsed() >= poll_timeout {
            return ClientError::Unavailable;
        }
        if let Err(error) = renew().await {
            return error;
        }
    }
}

async fn serve_connection(
    worker: &ConnectedWorker,
    mut subscription: Option<DeliverySubscription>,
    timing: WorkerTiming,
    mut shutdown: Pin<&mut impl Future<Output = ()>>,
    renewed: &mut bool,
    ConnectionDelivery {
        deliver,
        receipt_slot,
        #[cfg(unix)]
        worker_receipt,
        mut control,
    }: ConnectionDelivery<
        '_,
        impl AsyncFnMut(&ConnectedWorker, &DeliveryInputGate, Delivery) -> Result<(), ClientError>,
    >,
    (reports, observe, direct_windows, replay_directory): (
        Option<&mut ObservationReports>,
        &impl Fn(WorkerLifecycle),
        Arc<direct::DirectWindows>,
        Option<&std::path::Path>,
    ),
) -> ConnectionEnd {
    // Resolve any previous handoff before taking another offer. Reconnect
    // replays only the Receipt, so it cannot start another socket write.
    let replay_receipt = async {
        #[cfg(unix)]
        {
            worker_receipt.submit(worker).await
        }
        #[cfg(not(unix))]
        {
            Ok(())
        }
    };
    let replay = tokio::select! {
        biased;
        () = &mut shutdown => return ConnectionEnd::Stopped(Ok(())),
        result = replay_receipt => result,
    };
    if let Err(error) = replay
        && !offer_refused(&error)
    {
        return ConnectionEnd::Disconnected(error);
    }

    let heartbeat = Duration::from_millis(timing.heartbeat_interval_ms.get());
    let (renewed_tx, renewed_rx) = tokio::sync::watch::channel(false);
    let (polling, delivery_poll) = tokio::sync::watch::channel(Instant::now());
    let mut renewals = tokio::task::JoinSet::new();
    let heartbeat_worker = worker.clone();
    // Keep lease renewal separate from synchronous local storage.
    // Dropping the connection also drops the task for its generation.
    renewals.spawn(async move {
        let worker = &heartbeat_worker;
        let renewed = &renewed_tx;
        renew_worker(heartbeat, delivery_poll, || async move {
            worker.heartbeat().await?;
            renewed.send_replace(true);
            Ok(())
        })
        .await
    });
    let renew = async {
        // Even when no offers arrive, a responsive delivery loop can tick.
        let mut polling_tick = tokio::time::interval(heartbeat);
        polling_tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                biased;
                result = renewals.join_next() => {
                    return result.and_then(Result::ok).unwrap_or(ClientError::Unavailable);
                }
                _ = polling_tick.tick() => {
                    polling.send_replace(Instant::now());
                }
            }
        }
    };
    let managed = control.is_some();
    let direct_input = reports
        .as_deref()
        .and_then(ObservationReports::direct_input);
    let submit_direct = |offer: Delivery, retrying, tracking: direct::DirectTracking| {
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        let mut tracking = tracking;
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        if offer.socket_process.is_some() {
            let pending = Arc::clone(&receipt_slot.pending);
            let worker_pending = Arc::clone(worker_receipt);
            let directory = replay_directory.map(std::path::Path::to_owned);
            tracking.receipt = Some(direct::ReceiptProbe::new(move || {
                let queued = !pending.lock().expect("hook Receipt queue").is_empty()
                    || worker_pending
                        .0
                        .lock()
                        .expect("Worker Receipt slot")
                        .is_some();
                let directory = directory.clone();
                async move {
                    if !queued && let Some(directory) = directory {
                        return tokio::task::spawn_blocking(move || {
                            ReceiptStore::has_pending_in(&directory)
                        })
                        .await
                        .ok()?
                        .ok();
                    }
                    Some(queued)
                }
            }));
        }
        let input = direct_input.clone();
        let worker = worker.clone();
        async move {
            direct::submit(
                &worker,
                input
                    .as_ref()
                    .map(|(host, agents)| (host.as_ref(), agents.as_ref())),
                offer,
                retrying,
                tracking,
                timing.delivery_budget,
            )
            .await
        }
    };
    let mut direct_deliveries = DirectDeliveries::with_heartbeat(
        direct_windows.clone(),
        renewed_rx.clone(),
        Some(worker.clone()),
    );
    direct_deliveries.delivery_budget = timing.delivery_budget;
    let report = async {
        match reports {
            Some(reports) => {
                reports
                    .send_until_disconnected(
                        worker,
                        timing,
                        |report| direct_windows.observe(report),
                        || {
                            if !managed {
                                observe(WorkerLifecycle::SnapshotAccepted);
                            }
                        },
                    )
                    .await
            }
            None => pending().await,
        }
    };
    let stop_receipts = Notify::new();
    let forward_hook_receipts = subscription.is_some() && worker.supports_delivery_receipts();
    let receipts = async {
        if forward_hook_receipts {
            forward_receipts(&stop_receipts, receipt_slot, async |request| {
                worker.record_delivery_receipt(request).await?;
                observe(WorkerLifecycle::ReceiptRecorded);
                Ok(())
            })
            .await
        } else {
            stop_receipts.notified().await;
            Ok(())
        }
    };
    tokio::pin!(renew, report, receipts);
    let mut queued = QueuedOffers::default();
    let mut capacity_report = None;
    let result = loop {
        let has_capacity_report = capacity_report.is_some();
        let has_queued_work = !queued.work.is_empty();
        let can_take_offer = has_queued_work || !queued.notices.is_empty() || !has_capacity_report;
        let offer = tokio::select! {
            biased;
            () = &mut shutdown => break Ok(()),
            error = &mut renew => break Err(error),
            error = &mut report => break Err(error),
            result = &mut receipts => break result,
            request = ManagedConnection::next(control.as_deref_mut(), has_queued_work || has_capacity_report) => {
                let committed = Arc::clone(&request.committed);
                let retired = tokio::select! {
                    biased;
                    () = &mut shutdown => break Ok(()),
                    error = &mut renew => Err(error),
                    error = &mut report => Err(error),
                    result = managed_connection::retire(worker, request) => result,
                };
                match retired {
                    Ok(true) => return ConnectionEnd::Stopped(Ok(())),
                    Ok(false) => continue,
                    Err(error) if committed.load(std::sync::atomic::Ordering::Acquire) => {
                        return ConnectionEnd::Stopped(Err(error));
                    }
                    Err(error) => break Err(error),
                }
            }
            result = settle_capacity_report(&mut capacity_report), if has_capacity_report => {
                if let Err(error) = result {
                    break Err(error);
                }
                continue;
            }
            offer = async {
                match queued.take() {
                    Some(offer) => Ok(Some(offer)),
                    None => match subscription.as_mut() {
                        Some(subscription) => receive_for_delivery(
                        worker, subscription, &mut direct_deliveries, &submit_direct, replay_directory,
                    ).await,
                        None => pending().await,
                    },
                }
            }, if can_take_offer => offer,
        };
        let offer = match offer {
            Ok(Some(offer)) => offer,
            Ok(None) => break Err(ClientError::Unavailable),
            Err(error) => break Err(error),
        };
        if !worker.supports_delivery_input() {
            if offer.action.as_known() == Some(DeliveryAction::FencedHandOff)
                && let Err(error) = defer_unroutable_offer(worker, offer).await
            {
                break Err(error);
            }
            continue;
        }
        #[cfg(unix)]
        let input = DeliveryInputGate::with_worker_receipt(
            &offer,
            worker.generation(),
            Arc::clone(worker_receipt),
        );
        #[cfg(not(unix))]
        let input = DeliveryInputGate::for_offer(&offer, worker.generation());
        let mut delivery = Box::pin(deliver(worker, &input, offer));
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
            async || match subscription.as_mut() {
                Some(subscription) => {
                    receive_for_delivery(
                        worker,
                        subscription,
                        &mut direct_deliveries,
                        &submit_direct,
                        replay_directory,
                    )
                    .await
                }
                None => pending().await,
            },
            |offer| defer_capacity_offer(worker, offer),
            stop,
            delivery.as_mut(),
            &input,
            &mut queued,
            &mut capacity_report,
        )
        .await;
        match interrupted {
            DeliveryStep::Completed(Ok(())) => {}
            DeliveryStep::Completed(Err(error)) if offer_refused(&error) => {
                emit(
                    Priority::Routine,
                    format_args!("Delivery rejected: {error}"),
                );
            }
            DeliveryStep::Completed(Err(error)) => break Err(error),
            DeliveryStep::Interrupted { reason, completed } => {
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
                            settle_capacity_report(&mut capacity_report)
                        );
                        delivery
                            .or_else(|error| {
                                if offer_refused(&error) {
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
                drop(capacity_report.take());
                drop(direct_deliveries);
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
            drain_connection(
                settle_capacity_report(&mut capacity_report),
                receipts,
                renew,
            ),
            subscription,
        )
        .await;
    }
    ConnectionEnd::from_result(result)
}

/// One input handler runs at a time. Keep its confirmed socket handoff across
/// Server connections without taking ownership of the hook Receipt store.
#[cfg(unix)]
#[derive(Default)]
pub(crate) struct WorkerReceiptSlot(Mutex<Option<(String, RecordDeliveryReceiptRequest)>>);

#[cfg(unix)]
impl WorkerReceiptSlot {
    pub(crate) async fn record(
        &self,
        worker: &ConnectedWorker,
        request: RecordDeliveryReceiptRequest,
    ) -> Result<(), ClientError> {
        if let Some(receipt) = request.receipt.as_option() {
            emit(
                Priority::Routine,
                format_args!(
                    "worker_socket_write_complete: Delivery {:?}",
                    receipt.delivery_id
                ),
            );
        }
        *self.0.lock().expect("Worker Receipt slot") = Some((worker.node_id().to_owned(), request));
        self.submit(worker).await
    }

    pub(crate) async fn submit(&self, worker: &ConnectedWorker) -> Result<(), ClientError> {
        let pending = self.0.lock().expect("Worker Receipt slot").clone();
        let Some((node, request)) = pending else {
            return Ok(());
        };
        let delivery = request
            .receipt
            .as_option()
            .map(|receipt| receipt.delivery_id.clone())
            .unwrap_or_default();
        let result = if node == worker.node_id() {
            worker.record_delivery_receipt(request).await.map(|_| ())
        } else {
            emit(
                Priority::Cause,
                format_args!(
                    "worker_receipt_recording_failed: Delivery {delivery:?}, reason=node_changed"
                ),
            );
            *self.0.lock().expect("Worker Receipt slot") = None;
            return Ok(());
        };
        if let Err(error) = &result {
            emit(
                Priority::Cause,
                format_args!(
                    "worker_receipt_recording_failed: Delivery {delivery:?}, reason={}",
                    error.code()
                ),
            );
            if should_reconnect(*error) {
                return result;
            }
        }
        *self.0.lock().expect("Worker Receipt slot") = None;
        result
    }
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
    emit(Priority::Cause, format_args!("{diagnostic}"));
}

#[cfg(not(unix))]
const MAX_PENDING_RECEIPTS: usize = 64;
const READER_GATE_INITIAL_DELAY: Duration = Duration::from_millis(250);
const READER_GATE_MAX_DELAY: Duration = Duration::from_secs(5);

pub(crate) struct PendingHookReceipt {
    pub(crate) request: RecordDeliveryReceiptRequest,
    pub(crate) retry_at: Instant,
    retry_delay: Duration,
}

impl PendingHookReceipt {
    pub(crate) fn new(request: RecordDeliveryReceiptRequest) -> Self {
        Self {
            request,
            retry_at: Instant::now(),
            retry_delay: READER_GATE_INITIAL_DELAY,
        }
    }

    pub(crate) fn defer(&mut self, now: Instant) {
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
    pending: Arc<Mutex<VecDeque<PendingHookReceipt>>>,
    #[cfg(unix)]
    store: Mutex<Option<ReceiptStore>>,
    #[cfg(all(test, unix))]
    after_store_pause: Mutex<Option<(Arc<Notify>, Arc<Notify>)>>,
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

    #[cfg(test)]
    fn push(&self, request: RecordDeliveryReceiptRequest) {
        self.pending
            .lock()
            .expect("hook Receipt queue")
            .push_back(PendingHookReceipt::new(request));
        self.ready.notify_one();
    }

    fn push_if_absent(&self, request: RecordDeliveryReceiptRequest) {
        let mut pending = self.pending.lock().expect("hook Receipt queue");
        if !pending.iter().any(|item| item.request == request) {
            pending.push_back(PendingHookReceipt::new(request));
            drop(pending);
            self.ready.notify_one();
        }
    }

    async fn collect(
        &self,
        mut receive: impl AsyncFnMut() -> Result<ReceiptIntake, ClientError>,
        retry_delay: Duration,
    ) -> Result<(), ClientError> {
        let queue_is_full =
            || self.pending.lock().expect("hook Receipt queue").len() >= MAX_PENDING_RECEIPTS;
        loop {
            if queue_is_full() {
                emit(
                    Priority::Routine,
                    format_args!(
                        r#"{{"event":"hook_receipt_intake_waiting","reason":"queue_full"}}"#
                    ),
                );
                while queue_is_full() {
                    self.settled.notified().await;
                }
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
                let store = self.store.lock().expect("hook Receipt store");
                if let Err(error) = store.as_ref().map_or(Ok(()), |store| store.save(&request)) {
                    log_intake_failure(
                        "persist",
                        "store_unavailable",
                        receipt_delivery_id(&request),
                        Some(error.kind()),
                    );
                    continue;
                }
                self.push_if_absent(request);
            }
            #[cfg(all(test, unix))]
            {
                let pause = self.after_store_pause.lock().unwrap().take();
                if let Some((saved, resume)) = pause {
                    saved.notify_one();
                    resume.notified().await;
                }
            }
            #[cfg(not(unix))]
            self.push_if_absent(request);
            #[cfg(unix)]
            if let Some(mut peer) = peer {
                // A lost ACK leaves the original saved evidence pending.
                acknowledge_intake(&mut peer).await;
            }
        }
    }
}

#[cfg(unix)]
fn receipt_store_error(error: std::io::Error) -> ClientError {
    emit(
        Priority::Cause,
        format_args!(
            "Worker could not access its hook receipt queue: {}",
            error.kind()
        ),
    );
    ClientError::InvalidConfiguration
}

pub(crate) enum ReceiptSubmission {
    Accepted,
    Rejected(ClientError),
    Retry,
}

/// What a definitive receipt RPC response permits the queue owner to do.
/// A transport or other unknown failure never settles evidence.
pub(crate) fn classify_receipt_submission(
    outcome: Result<(), ClientError>,
) -> Result<ReceiptSubmission, ClientError> {
    match outcome {
        Ok(()) => Ok(ReceiptSubmission::Accepted),
        Err(error @ ClientError::RunRejected(_))
            if matches!(
                error.code(),
                "ledger_event_kind_unavailable" | "delivery_observation_unavailable"
            ) =>
        {
            Ok(ReceiptSubmission::Retry)
        }
        Err(error)
            if delivery_refused(&error)
                || (matches!(error, ClientError::RunRejected(_))
                    && matches!(
                        error.code(),
                        "delivery_receipt_evidence_invalid" | "ledger_command_conflict"
                    )) =>
        {
            Ok(ReceiptSubmission::Rejected(error))
        }
        Err(error) => Err(error),
    }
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
        let submitted = request.clone();
        let late = request.require_input_admission;
        let outcome = submit(request).await;
        if late && outcome == Err(ClientError::ProtocolIncompatible) {
            receipts.pending.lock().expect("hook Receipt queue")[index].defer(Instant::now());
            continue;
        }
        let rejected = match classify_receipt_submission(outcome)? {
            ReceiptSubmission::Retry => {
                receipts.pending.lock().expect("hook Receipt queue")[index].defer(Instant::now());
                continue;
            }
            ReceiptSubmission::Rejected(error) => {
                emit(
                    Priority::Routine,
                    format_args!("Hook receipt rejected: {error}"),
                );
                true
            }
            ReceiptSubmission::Accepted => false,
        };
        #[cfg(unix)]
        if let Some(store) = receipts.store.lock().expect("hook Receipt store").as_ref() {
            store
                .settle(&submitted, rejected)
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

// Allow one eight-seat Task burst to queue behind the active handler.
const PENDING_WORK_OFFERS: usize = 8;
const PENDING_MESSAGE_NOTICES: usize = 3;

#[derive(Default)]
struct QueuedOffers {
    work: VecDeque<Delivery>,
    notices: VecDeque<Delivery>,
}

impl QueuedOffers {
    fn push(&mut self, offer: Delivery) -> Option<Delivery> {
        if is_message_notice_offer(&offer) {
            if self.notices.len() == PENDING_MESSAGE_NOTICES {
                return Some(offer);
            }
            self.notices.push_back(offer);
        } else {
            if self.work.len() == PENDING_WORK_OFFERS {
                return Some(offer);
            }
            self.work.push_back(offer);
        }
        None
    }

    fn take(&mut self) -> Option<Delivery> {
        self.work.pop_front().or_else(|| self.notices.pop_front())
    }
}

async fn receive_for_delivery<
    F: Future<Output = Result<direct::AttemptOutcome, ClientError>> + Send + 'static,
>(
    worker: &ConnectedWorker,
    subscription: &mut DeliverySubscription,
    direct: &mut DirectDeliveries,
    submit_direct: &impl Fn(Delivery, bool, direct::DirectTracking) -> F,
    replay_directory: Option<&std::path::Path>,
) -> Result<Option<Delivery>, ClientError> {
    loop {
        tokio::select! {
            biased;
            offer = receive_negotiated_offer(worker, subscription) => {
                match offer? {
                    Some(offer) if matches!(
                        offer.action.as_known(),
                        Some(DeliveryAction::DirectHandOff | DeliveryAction::FirstInput)
                    ) || offer.socket_process.is_some() || crate::delivery::is_codex_delivery_check(&offer)
                        || (offer.action.as_known() == Some(DeliveryAction::Reconcile)
                            && crate::delivery::is_reconcilable_notice(&offer)) => {
                        if worker.supports_direct_delivery() {
                            let receipt = replay_directory
                                .filter(|_| offer.retransmission && !offer.short_reference.is_empty())
                                .map(|directory| direct::ReceiptProbe::from_replay(
                                    directory.to_owned(), offer.short_reference.clone(),
                                ));
                            direct.push_with_receipt(offer, submit_direct, receipt);
                        }
                    }
                    Some(offer) if offer.action.as_known() == Some(DeliveryAction::WithdrawDirect) => {
                        if worker.supports_direct_delivery() {
                            direct.withdraw(&offer);
                        }
                    }
                    other => return Ok(other),
                }
            }
            result = direct.advance(submit_direct) => result?,
        }
    }
}

async fn receive_compatible_offer(
    subscription: &mut DeliverySubscription,
    legacy_handoff: bool,
) -> Result<Option<Delivery>, ClientError> {
    while let Some(mut offer) = subscription.receive().await? {
        if legacy_handoff
            && offer.action.as_known() == Some(DeliveryAction::HandOff)
            && offer.owned_binding_revision.is_none()
        {
            offer.action = DeliveryAction::FencedHandOff.into();
        }
        match validate_received_offer(&offer) {
            Ok(()) => return Ok(Some(offer)),
            Err(reason) => emit(
                Priority::Routine,
                format_args!("Delivery offer rejected: {reason}"),
            ),
        }
    }
    Ok(None)
}

async fn receive_negotiated_offer(
    worker: &ConnectedWorker,
    subscription: &mut DeliverySubscription,
) -> Result<Option<Delivery>, ClientError> {
    while let Some(offer) =
        receive_compatible_offer(subscription, worker.supports_direct_delivery()).await?
    {
        let required = match (offer.action.as_known(), offer.purpose.as_known()) {
            (Some(DeliveryAction::DirectHandOff), Some(DeliveryPurpose::TeamMessage))
                if offer.owned_message_placement.is_some() =>
            {
                if worker.supports_owned_message_delivery() {
                    return Ok(Some(offer));
                }
                "owned Message Delivery"
            }
            (_, _)
                if offer.owned_binding_revision.is_some()
                    && !worker.supports_owned_task_delivery() =>
            {
                "owned Task Delivery"
            }
            (Some(DeliveryAction::CheckRecovery), _) if !worker.supports_delivery_recovery() => {
                "Delivery recovery"
            }
            (Some(action), Some(DeliveryPurpose::TaskCancellation))
                if action != DeliveryAction::Reconcile
                    && !worker.supports_cancellation_notices() =>
            {
                "Task cancellation notices"
            }
            _ => return Ok(Some(offer)),
        };
        emit(
            Priority::Routine,
            format_args!("Delivery offer rejected: missing negotiated capability {required}"),
        );
    }
    Ok(None)
}

fn offer_refused(error: &ClientError) -> bool {
    *error == ClientError::DeliveryPayloadSizeUnsupported || delivery_refused(error)
}

fn is_message_notice_offer(offer: &Delivery) -> bool {
    offer.purpose.as_known() == Some(DeliveryPurpose::TeamMessage)
}

async fn settle_capacity_report<F: Future<Output = Result<(), ClientError>>>(
    report: &mut Option<Pin<Box<F>>>,
) -> Result<(), ClientError> {
    let result = match report {
        Some(report) => report.as_mut().await,
        None => return Ok(()),
    };
    *report = None;
    result
}

// Hold separate bounded FIFOs for work and notices. While the one
// connection-wide overflow report is pending, leave further offers in the
// subscription. Keep polling the current handler and connection stop signal.
async fn supervise_delivery<F: Future<Output = Result<(), ClientError>>>(
    mut receive: impl AsyncFnMut() -> Result<Option<Delivery>, ClientError>,
    mut defer_overflow: impl FnMut(Delivery) -> F,
    stop: impl Future<Output = Result<(), ClientError>>,
    mut delivery: Pin<&mut impl Future<Output = Result<(), ClientError>>>,
    input: &DeliveryInputGate,
    queued: &mut QueuedOffers,
    capacity_report: &mut Option<Pin<Box<F>>>,
) -> DeliveryStep {
    tokio::pin!(stop);
    let mut completed = None;
    let mut report_started = capacity_report.is_some();
    let interrupted = loop {
        if capacity_report.is_some() {
            let result = tokio::select! {
                biased;
                result = &mut stop => {
                    if !report_started {
                        *capacity_report = None;
                    }
                    break result;
                }
                result = async {
                    report_started = true;
                    settle_capacity_report(capacity_report).await
                } => result,
                result = async {
                    match completed {
                        Some(result) => result,
                        None => delivery.as_mut().await,
                    }
                } => return DeliveryStep::Completed(result),
            };
            if let Err(error) = result {
                break Err(error);
            }
            if let Some(result) = completed {
                return DeliveryStep::Completed(result);
            }

            // Probe for a ready EOF before giving the handler a turn. Give it
            // that turn even if a steady stream would fill the queue again.
            let next = receive();
            tokio::pin!(next);
            let next = tokio::select! {
                biased;
                result = &mut stop => break result,
                next = poll_fn(|cx| Poll::Ready(next.as_mut().poll(cx))) => next,
            };
            match next {
                Poll::Ready(Ok(Some(offer))) => {
                    if let Some(offer) = queued.push(offer) {
                        *capacity_report = Some(Box::pin(defer_overflow(offer)));
                        report_started = false;
                    }
                }
                Poll::Ready(Ok(None)) => break Err(ClientError::Unavailable),
                Poll::Ready(Err(error)) => break Err(error),
                Poll::Pending => {}
            }
            if let Poll::Ready(result) = poll_fn(|cx| Poll::Ready(delivery.as_mut().poll(cx))).await
            {
                if capacity_report.is_none() {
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
                Ok(Some(offer)) => {
                    if let Some(offer) = queued.push(offer) {
                        *capacity_report = Some(Box::pin(defer_overflow(offer)));
                        report_started = false;
                    }
                }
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
    }
}

fn interrupted_delivery_result(
    interruption: Result<(), ClientError>,
    completed: Result<(), ClientError>,
) -> Result<(), ClientError> {
    if interruption.is_err_and(should_reconnect)
        && completed.is_err_and(|error| !should_reconnect(error) && !offer_refused(&error))
    {
        return completed;
    }
    interruption
}

enum DeliveryStep {
    Completed(Result<(), ClientError>),
    Interrupted {
        reason: Result<(), ClientError>,
        completed: Option<Result<(), ClientError>>,
    },
}

/// Whether a transient failure permits opening another Worker generation.
///
/// This policy controls connection setup, independently of CLI retry guidance.
#[must_use]
pub fn transient_worker_connection_failure(failure: ClientError) -> bool {
    use azami_client::MemberBindingFailure as Binding;

    match failure {
        ClientError::Unavailable
        | ClientError::DeadlineExceeded
        | ClientError::WaitPreparationDeadlineExceeded(_)
        | ClientError::LedgerReaderUnavailable
        | ClientError::LedgerReaderDeadlineExceeded
        | ClientError::MemberBinding(
            Binding::ObservationUnavailable(_)
            | Binding::PreparationTimedOut
            | Binding::ExchangeTimedOut
            | Binding::VerificationTimedOut(_),
        ) => true,
        ClientError::RunRejected(_) => matches!(
            failure.code(),
            "worker_delivery_connection_expired" | "delivery_input_lease_active"
        ),
        _ => false,
    }
}

fn should_reconnect(failure: ClientError) -> bool {
    // An uncertain Delivery also needs a new connection, with no RPC replay.
    transient_worker_connection_failure(failure) || failure == ClientError::OutcomeUnknown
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
mod tests;
