//! Outbound transport lifecycle for a Node Worker.

use std::{
    collections::hash_map::RandomState,
    future::{Future, pending},
    hash::BuildHasher,
    pin::Pin,
    sync::Arc,
    time::Duration,
};

use crate::host::ObservationReports;
use azami_agent_runtime::AgentCatalog;
use azami_client::{
    Client, ClientError, ConnectedWorker, Delivery, DeliverySubscription, WorkerHandshake,
    WorkerResources,
};
use azami_config::WorkerTiming;
use azami_plugin::WorkerHost;
use tokio::time::{Instant, MissedTickBehavior, interval_at, sleep};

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
    mut host: Option<Box<dyn WorkerHost>>,
    shutdown: impl Future<Output = ()>,
    mut on_connected: impl FnMut(&ConnectedWorker),
    mut deliver: impl AsyncFnMut(Delivery) -> Result<(), ClientError>,
) -> Result<(), ClientError> {
    tokio::pin!(shutdown);
    let mut reports: Option<ObservationReports> = None;
    let mut delay = timing.reconnect_initial_delay;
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
            let worker = if host.is_some() || reports.is_some() {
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
                on_connected(&worker);
                let mut renewed = false;
                let result = serve_connection(
                    &worker,
                    subscription,
                    timing,
                    shutdown.as_mut(),
                    &mut renewed,
                    &mut deliver,
                    observation_reports,
                )
                .await;
                if renewed {
                    delay = timing.reconnect_initial_delay;
                }
                match result {
                    Ok(()) => return Ok(()),
                    Err(failure) => failure,
                }
            }
            Err(failure) => failure,
        };
        if !failure.retry_safe() {
            return Err(failure);
        }
        tokio::select! {
            biased;
            () = &mut shutdown => return Ok(()),
            () = sleep(reconnect_wait(delay, timing.reconnect_max_delay)) => {}
        }
        delay = delay.saturating_mul(2).min(timing.reconnect_max_delay);
    }
}

async fn serve_connection(
    worker: &ConnectedWorker,
    mut subscription: DeliverySubscription,
    timing: WorkerTiming,
    mut shutdown: Pin<&mut impl Future<Output = ()>>,
    renewed: &mut bool,
    deliver: &mut impl AsyncFnMut(Delivery) -> Result<(), ClientError>,
    reports: Option<&mut ObservationReports>,
) -> Result<(), ClientError> {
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
            Some(reports) => {
                reports
                    .send_until_disconnected(worker, timing.reconnect_initial_delay)
                    .await
            }
            None => pending().await,
        }
    };
    tokio::pin!(renew, report);
    let result = loop {
        let offer = tokio::select! {
            biased;
            () = &mut shutdown => break Ok(()),
            error = &mut renew => break Err(error),
            error = &mut report => break Err(error),
            offer = subscription.receive() => offer,
        };
        let offer = match offer {
            Ok(Some(offer)) => offer,
            Ok(None) => break Err(ClientError::Unavailable),
            Err(error) => break Err(error),
        };
        let delivery = deliver(offer);
        tokio::pin!(delivery);
        let interrupted = tokio::select! {
            biased;
            () = &mut shutdown => DeliveryStep::Interrupted(Ok(())),
            error = &mut renew => DeliveryStep::Interrupted(Err(error)),
            error = &mut report => DeliveryStep::Interrupted(Err(error)),
            result = &mut delivery => DeliveryStep::Completed(result),
        };
        match interrupted {
            DeliveryStep::Completed(Ok(())) => {}
            DeliveryStep::Completed(Err(error)) => break Err(error),
            DeliveryStep::Interrupted(result) => {
                drop(subscription);
                let _ = delivery.await;
                *renewed = *renewed_rx.borrow();
                return result;
            }
        }
    };
    *renewed = *renewed_rx.borrow();
    result
}

enum DeliveryStep {
    Completed(Result<(), ClientError>),
    Interrupted(Result<(), ClientError>),
}

fn reconnect_wait(delay: Duration, maximum: Duration) -> Duration {
    let room_ms = (maximum - delay).min(delay).as_millis() as u64;
    let jitter = RandomState::new().hash_one(()) % room_ms.saturating_add(1);
    delay.saturating_add(Duration::from_millis(jitter))
}
