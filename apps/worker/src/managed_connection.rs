//! Control between the service host and one delivery child.

use std::time::Duration;

use azami_client::{ClientError, ConnectedWorker, WorkerRetirementAction as Action};
use serde::{Deserialize, Serialize};
use tokio::{
    sync::{mpsc, oneshot},
    time::{Instant, timeout_at},
};

pub struct GenerationReady {
    pub worker: ConnectedWorker,
    pub open: oneshot::Sender<()>,
    pub opened: oneshot::Receiver<()>,
}

pub struct Retirement {
    pub transition: String,
    pub generation: String,
    pub expires: Instant,
    pub prepared: oneshot::Sender<Result<(), ClientError>>,
    pub commit: oneshot::Receiver<()>,
    pub committed: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub retired: oneshot::Sender<Result<(), ClientError>>,
}

/// Private control for the delivery loop. The host side must bind IPC to its
/// actual child before sending a request here.
pub struct ManagedConnection {
    pub ready: mpsc::Sender<GenerationReady>,
    pub retirements: mpsc::Receiver<Retirement>,
    pub admission: Option<tokio::sync::watch::Sender<AdmissionProgress>>,
    pub receipt_data_directory: std::path::PathBuf,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AdmissionProgress {
    Connecting,
    ServerUnavailable,
    ServerIncompatible,
    RetirementCheckWaiting,
    PreparingObservations,
    ObservationSetupFailed,
}

impl ManagedConnection {
    pub(crate) fn report(&self, progress: AdmissionProgress) {
        if let Some(admission) = &self.admission {
            admission.send_if_modified(|previous| {
                let changed = *previous != progress;
                *previous = progress;
                changed
            });
        }
    }

    pub(crate) async fn allow_input(&self, worker: &ConnectedWorker) -> Result<(), ClientError> {
        let (open, wait) = oneshot::channel();
        let (opened, verified) = oneshot::channel();
        let deadline = Instant::now() + Duration::from_secs(10);
        timeout_at(
            deadline,
            self.ready.send(GenerationReady {
                worker: worker.clone(),
                open,
                opened: verified,
            }),
        )
        .await
        .map_err(|_| ClientError::DeadlineExceeded)?
        .map_err(|_| ClientError::Unavailable)?;
        timeout_at(deadline, wait)
            .await
            .map_err(|_| ClientError::DeadlineExceeded)?
            .map_err(|_| ClientError::Unavailable)?;
        worker.heartbeat().await?;
        opened.send(()).map_err(|_| ClientError::Unavailable)
    }

    pub(crate) async fn next(control: Option<&mut Self>, queued: bool) -> Retirement {
        if let Some(control) = control
            && !queued
            && let Some(request) = control.retirements.recv().await
        {
            return request;
        }
        std::future::pending().await
    }
}

/// Called only between accepted offers, with no accepted queued delivery.
pub(crate) async fn retire(
    worker: &ConnectedWorker,
    request: Retirement,
) -> Result<bool, ClientError> {
    let Retirement {
        transition,
        generation,
        expires,
        prepared,
        commit,
        committed: _,
        retired,
    } = request;
    if generation != worker.generation() || Instant::now() >= expires || prepared.is_closed() {
        let _ = prepared.send(Err(ClientError::Unavailable));
        return Ok(false);
    }
    let transition_ref = &transition;
    let run = |action| async move {
        timeout_at(
            expires,
            worker.retire_delivery_generation(transition_ref, action),
        )
        .await
        .unwrap_or(Err(ClientError::DeadlineExceeded))
    };
    if let Err(error) = run(Action::Pause).await {
        let refused = matches!(
            error,
            ClientError::ProtocolIncompatible | ClientError::WorkerRetirement(_)
        );
        let _ = prepared.send(Err(error));
        if refused {
            return Ok(false);
        }
        // A lost pause response might leave the server paused. Release it or
        // reconnect before admitting work on a different generation.
        worker
            .retire_delivery_generation(&transition, Action::Release)
            .await?;
        return Ok(false);
    }
    if prepared.send(Ok(())).is_err() || !matches!(timeout_at(expires, commit).await, Ok(Ok(()))) {
        worker
            .retire_delivery_generation(&transition, Action::Release)
            .await?;
        let _ = retired.send(Err(ClientError::DeadlineExceeded));
        return Ok(false);
    }
    match run(Action::Seal).await {
        Ok(()) => {
            // Even if this response is lost the old gate never reopens.
            let _ = retired.send(Ok(()));
            Ok(true)
        }
        Err(error) => {
            // If a committed Seal cannot be disambiguated, keep admission
            // closed and leave recovery to the host's observed exit state.
            worker
                .retire_delivery_generation(&transition, Action::Release)
                .await
                .map_err(|_| ClientError::OutcomeUnknown)?;
            let _ = retired.send(Err(error));
            Ok(false)
        }
    }
}
