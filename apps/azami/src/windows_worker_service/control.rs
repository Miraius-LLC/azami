//! Logon-scoped Worker control and live status.

use std::{io, path::PathBuf, time::Duration};

use azami_cli::{
    ServiceFailure,
    build_identity::{COMMIT, VERSION},
};
use azami_plugin::windows_process::{LocalPipe, Process, connect_peer, current_logon};
use azami_worker::WorkerLifecycle;
use serde::{Deserialize, Serialize};
use tokio::{
    io::{AsyncReadExt as _, AsyncWriteExt as _},
    sync::watch,
    task::JoinHandle,
    time::{Instant, timeout, timeout_at},
};

use super::{Registration, Result};

const STATUS: u8 = 1;
const STOP: u8 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Connection {
    Starting,
    Connected,
    Disconnected,
    Stopping,
    Failed,
}

impl Connection {
    fn observe(self, event: &WorkerLifecycle) -> Self {
        match event {
            WorkerLifecycle::Connected | WorkerLifecycle::Restored => Self::Connected,
            WorkerLifecycle::Interrupted => Self::Disconnected,
            WorkerLifecycle::Stopping => Self::Stopping,
            WorkerLifecycle::Failed => Self::Failed,
            _ => self,
        }
    }
}

#[derive(Deserialize, Serialize)]
pub(super) struct Runtime {
    pub(super) pid: u32,
    birth: u64,
    pub(super) version: String,
    pub(super) commit: String,
    pub(super) connection: Connection,
    pub(super) adapter: Option<Adapter>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub(super) enum Adapter {
    Inactive,
    Active { endpoint: PathBuf },
}

#[derive(Clone)]
struct RuntimeState {
    connection: Connection,
    adapter: Option<Adapter>,
}

fn endpoint() -> io::Result<PathBuf> {
    let auth = current_logon()?.authentication;
    Ok(format!(
        r"\\.\pipe\azami-worker-login-{:08x}-{:08x}",
        auth.high_part(),
        auth.low_part()
    )
    .into())
}

pub(crate) struct Managed {
    status: watch::Sender<RuntimeState>,
    stop: watch::Receiver<bool>,
    task: JoinHandle<()>,
}

impl Managed {
    pub(super) fn start() -> Result<Self> {
        let path = endpoint().map_err(|_| ServiceFailure::StartFailed)?;
        Self::listen(&path)
    }

    fn listen(path: &std::path::Path) -> Result<Self> {
        let listener =
            crate::owned_worker::windows::listen(path).map_err(|_| ServiceFailure::StartFailed)?;
        let process = Process::open(std::process::id()).map_err(|_| ServiceFailure::StartFailed)?;
        let (status, reported) = watch::channel(RuntimeState {
            connection: Connection::Starting,
            adapter: None,
        });
        let (shutdown, stop) = watch::channel(false);
        let task = tokio::spawn(async move {
            while let Ok(mut pipe) = listener.accept().await {
                let _ = timeout(
                    Duration::from_secs(1),
                    respond(&mut pipe, &process, &reported, &shutdown),
                )
                .await;
            }
        });
        Ok(Self { status, stop, task })
    }

    pub(crate) fn observe(&self, event: &WorkerLifecycle) {
        self.status.send_if_modified(|status| {
            let updated = status.connection.observe(event);
            let changed = status.connection != updated;
            status.connection = updated;
            changed
        });
    }

    pub(crate) fn report_adapter(&self, endpoint: Option<PathBuf>) {
        self.status.send_modify(|status| {
            status.adapter = Some(match endpoint {
                Some(endpoint) => Adapter::Active { endpoint },
                None => Adapter::Inactive,
            });
        });
    }

    pub(crate) async fn shutdown(&self) {
        let mut stop = self.stop.clone();
        let _ = stop.wait_for(|requested| *requested).await;
    }
}

impl Drop for Managed {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn respond(
    pipe: &mut LocalPipe,
    process: &Process,
    status: &watch::Receiver<RuntimeState>,
    shutdown: &watch::Sender<bool>,
) -> io::Result<()> {
    Process::peer(pipe)?;
    let request = pipe.read_u8().await?;
    if !matches!(request, STATUS | STOP) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let observed = status.borrow().clone();
    let connection = if request == STOP || *shutdown.borrow() {
        Connection::Stopping
    } else {
        observed.connection
    };
    let body = serde_json::to_vec(&Runtime {
        pid: process.pid,
        birth: process.birth,
        version: VERSION.into(),
        commit: COMMIT.into(),
        connection,
        adapter: observed.adapter,
    })?;
    pipe.write_u16(u16::try_from(body.len()).map_err(io::Error::other)?)
        .await?;
    pipe.write_all(&body).await?;
    if request == STOP {
        shutdown.send_replace(true);
    }
    Ok(())
}

async fn request(
    registration: &Registration,
    command: u8,
    deadline: Instant,
) -> Result<Option<(Runtime, Process)>> {
    let path = endpoint().map_err(|_| ServiceFailure::OperationFailed)?;
    // An inactive task can be inspected or removed after its executable is moved.
    let connected = match registration.start_image() {
        Ok(expected) => connect_peer(&path, expected),
        Err(_) => return Ok(None),
    };
    let (pipe, process) = match connected {
        Ok(connected) => connected,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(ServiceFailure::DefinitionConflict),
    };
    let response = exchange(pipe, &process, command, deadline).await?;
    Ok(Some((response, process)))
}

async fn exchange(
    mut pipe: LocalPipe,
    process: &Process,
    command: u8,
    deadline: Instant,
) -> Result<Runtime> {
    let response = timeout_at(deadline, async {
        pipe.write_u8(command).await?;
        let size = pipe.read_u16().await?;
        if size > 1024 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut body = vec![0; usize::from(size)];
        pipe.read_exact(&mut body).await?;
        serde_json::from_slice::<Runtime>(&body).map_err(io::Error::other)
    })
    .await
    .map_err(|_| ServiceFailure::StopTimeout)?
    .map_err(|_| ServiceFailure::OperationFailed)?;
    if response.pid != process.pid || response.birth != process.birth {
        return Err(ServiceFailure::DefinitionConflict);
    }
    Ok(response)
}

pub(super) async fn inspect(
    registration: &Registration,
    deadline: Instant,
) -> Result<Option<Runtime>> {
    Ok(request(registration, STATUS, deadline)
        .await?
        .map(|(runtime, _)| runtime))
}

pub(super) async fn stop(
    registration: &Registration,
    deadline: Instant,
) -> Result<Option<Process>> {
    Ok(request(registration, STOP, deadline)
        .await?
        .map(|(_, process)| process))
}

#[cfg(test)]
mod tests {
    use super::*;
    use azami_plugin::windows_process::image;

    #[tokio::test]
    async fn login_worker_reports_its_live_connection_and_accepts_cooperative_stop() {
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut id = [0; 8];
        getrandom::fill(&mut id).unwrap();
        let path = PathBuf::from(format!(
            r"\\.\pipe\azami-worker-control-test-{}",
            hex::encode(id)
        ));
        let expected = image(&std::env::current_exe().unwrap()).unwrap();
        let worker = Managed::listen(&path).unwrap();
        let endpoint = PathBuf::from(r"\\.\pipe\fixture-terminal");
        worker.report_adapter(Some(endpoint.clone()));
        for (event, expected_state) in [
            (WorkerLifecycle::Subscribed, Connection::Starting),
            (WorkerLifecycle::Connected, Connection::Connected),
            (WorkerLifecycle::Interrupted, Connection::Disconnected),
            (WorkerLifecycle::Restored, Connection::Connected),
        ] {
            worker.observe(&event);
            let (pipe, process) = connect_peer(&path, expected).unwrap();
            let status = exchange(pipe, &process, STATUS, deadline).await.unwrap();
            assert_eq!(status.pid, std::process::id());
            assert_eq!(status.connection, expected_state);
            assert!(matches!(
                status.adapter,
                Some(Adapter::Active { endpoint: reported }) if reported == endpoint
            ));
            assert!(!*worker.stop.borrow());
        }
        worker.report_adapter(None);
        let (pipe, process) = connect_peer(&path, expected).unwrap();
        let status = exchange(pipe, &process, STOP, deadline).await.unwrap();
        assert_eq!(status.connection, Connection::Stopping);
        assert!(matches!(status.adapter, Some(Adapter::Inactive)));
        timeout_at(deadline, worker.shutdown()).await.unwrap();
        assert!(!process.wait_for_exit(0).unwrap());
    }
}
