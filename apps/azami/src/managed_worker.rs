//! Managed Worker process replacement. The supervisor keeps the receipt socket.

use std::{
    collections::BTreeMap,
    future::Future,
    io::{self, Read as _},
    os::unix::fs::{FileTypeExt as _, MetadataExt as _, PermissionsExt as _},
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use azami_cli::WorkerRetirementReason;
use azami_client::{Client, ClientError};
use azami_config::WorkerTiming;
use azami_plugin::WorkerHost;
use azami_worker::{
    claude::LocalClaudeStart,
    continuation::{ContinuationIngress, VerifiedContinuationUse, report_discard},
    diagnostics::{Priority, emit, inherit_sink},
    hook_receipts::LocalHookReport,
    hook_receipts::{Listener, ReceiptPayload, ReceiptStore},
    managed_connection::{AdmissionProgress, GenerationReady, ManagedConnection, Retirement},
    receipt_host::{ReceiptChild, ReceiptClaim, ReceiptHost, ReceiptHostError, ReceiptSettlement},
    reconnect::{
        REQUEST_BUDGET, Reply as ReconnectReply, VerifiedReconnect, reply as reconnect_reply,
    },
    target_resolution,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest as _, Sha256};
use tokio::{
    io::{AsyncReadExt as _, AsyncWriteExt as _},
    net::{UnixListener, UnixStream, unix::OwnedWriteHalf},
    process::{Child, Command},
    sync::{OwnedSemaphorePermit, Semaphore, mpsc, oneshot, watch},
    time::{Instant, timeout},
};

#[cfg(test)]
#[path = "managed_worker/tests.rs"]
pub(crate) mod tests;

pub(crate) const CHILD_TOKEN: &str = "AZAMI_MANAGED_WORKER_CHILD_TOKEN";
const CHILD_SOCKET: &str = "AZAMI_MANAGED_WORKER_CHILD_SOCKET";
const CHILD_ADMISSION_STATUS: &str = "AZAMI_MANAGED_WORKER_ADMISSION_STATUS";
const CHILD_REPLACEMENT: &str = "AZAMI_MANAGED_WORKER_REPLACEMENT";
const CHILD_PROTOCOL: &str = "AZAMI_MANAGED_WORKER_CHILD_PROTOCOL";
// The installer and activation record retain their existing format.
const HOST_VERSION: u32 = 1;
// Version 13 carries the original hook deadline to the delivery child.
const CHILD_VERSION: u32 = 13;
const PROBE: &str = "__azami-managed-worker-protocol";

pub(crate) fn probe_invocation() -> bool {
    let mut args = std::env::args_os().skip(1);
    if !args.next().is_some_and(|arg| arg == PROBE) || args.next().is_some() {
        return false;
    }
    if let Ok(version) = child_version(std::env::var_os(CHILD_PROTOCOL).as_deref()) {
        println!("azami-managed-worker:{version}");
    }
    true
}
fn child_version(requested: Option<&std::ffi::OsStr>) -> Result<u32, Error> {
    match requested.and_then(std::ffi::OsStr::to_str) {
        Some(value) if value == CHILD_VERSION.to_string() => Ok(CHILD_VERSION),
        _ => Err(Error::ChildProtocolMismatch),
    }
}

const FRAME_LIMIT: usize = 128 * 1024;
const START_BUDGET: Duration = Duration::from_secs(12);
const DRAIN_BUDGET: Duration = Duration::from_secs(26);
const RECEIPT_REPLY_BUDGET: Duration = Duration::from_secs(5);
const EXIT_BUDGET: Duration = Duration::from_secs(8);
const ACTIVATE_BUDGET: Duration = Duration::from_secs(60);
// An installer waits for this check while the old child still delivers.
const ACTIVATION_PROBE_BUDGET: Duration = Duration::from_secs(3);
/// A child still running this long after it first became ready was not part of
/// a crash loop, even if the Server was away for a while.
const STEADY_CHILD: Duration = Duration::from_secs(10 * 60);
const CHILD_EXIT_GRACE: Duration = Duration::from_millis(100);
const START_RETRY_MIN: Duration = Duration::from_secs(1);
const START_RETRY_MAX: Duration = Duration::from_secs(30);

#[derive(Debug, thiserror::Error)]
pub(crate) enum Error {
    #[error("managed Worker I/O failed")]
    Io(#[from] io::Error),
    #[error("managed Worker control protocol rejected the message")]
    Protocol,
    #[error(
        "managed Worker host and delivery child use different protocols; start them from the same build"
    )]
    ChildProtocolMismatch,
    #[error("managed Worker phase timed out")]
    Timeout,
    #[error("delivery child exited before it connected to its host ({0})")]
    ChildExited(std::process::ExitStatus),
    #[error("managed Worker replacement was refused")]
    Refused,
    #[error("managed Worker retirement was refused")]
    RetirementRefused {
        reason: WorkerRetirementReason,
        released: bool,
    },
    #[error("delivery child reported a different server origin")]
    ChildOriginMismatch,
    #[error("delivery child recovery could not verify its Node: {0}")]
    RecoveryNode(RecoveryNodeError),
    #[error("the retired Worker's replacement is waiting for readiness confirmation")]
    ReplacementWaiting,
    #[error("the retired Worker's replacement could not negotiate safe retirement support")]
    ReplacementUnsupported,
    #[error("delivery child is busy or lacks a safe reservation fence")]
    Busy,
    #[error("selected executable changed during activation")]
    TargetChanged,
    #[error("installer disconnected before activation committed")]
    InstallerDisconnected,
    #[error("managed Worker is stopping")]
    Stopping,
    #[error("managed Worker receipt handling failed")]
    Receipt(#[from] ReceiptHostError),
    #[error("managed Worker connection failed")]
    Transport(#[from] ClientError),
}

impl Error {
    /// Whether another start can succeed without any change. An exit status is
    /// the child's own refusal. A signal comes from outside it, for example when
    /// the system runs out of memory.
    fn start_can_recover(&self) -> bool {
        use rustix::io::Errno;
        use std::os::unix::process::ExitStatusExt as _;
        match self {
            Self::Timeout => true,
            Self::Io(error) => matches!(
                error.raw_os_error().map(Errno::from_raw_os_error),
                Some(Errno::AGAIN | Errno::NOMEM)
            ),
            Self::ChildExited(exit) => exit.signal().is_some(),
            _ => false,
        }
    }

    /// The first start also follows a newer selection. Later starts must keep the
    /// executable that they were asked to run.
    fn first_start_can_recover(&self) -> bool {
        self.start_can_recover() || matches!(self, Self::TargetChanged)
    }
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum RecoveryNodeError {
    #[error("the host has no verified Node")]
    Unknown,
    #[error("the child reported a different Node")]
    Mismatch,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Hello {
    version: u32,
    token: String,
    fingerprint: String,
    build: String,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum ToChild {
    Open {
        generation: String,
    },
    DeclineOpen {
        generation: String,
    },
    Prepare {
        transition: String,
        generation: String,
    },
    Commit {
        transition: String,
    },
    Receipt {
        attempt: u64,
        generation: String,
        receipt: Box<ReceiptPayload>,
    },
    Continuation(Box<VerifiedContinuationUse>),
    SessionStart {
        target: String,
        session: String,
    },
    LocalSessionStart(LocalClaudeStart),
    Reconnect {
        attempt: u64,
        evidence: Box<VerifiedReconnect>,
    },
    ResolveTargets {
        attempt: u64,
        generation: String,
        request: target_resolution::Request,
    },
    AntigravityInvocation {
        attempt: u64,
        generation: String,
        pid: u32,
        expires: Duration,
        invocation: azami_agent_runtime::agy::NoticeInvocation,
    },
    Stop,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum FromChild {
    AdapterObservation {
        observation: Option<azami_plugin::worker::AdapterObservation>,
    },
    Admission {
        progress: AdmissionProgress,
    },
    Ready {
        origin: String,
        node: String,
        generation: String,
        retirement_ready: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        adapter: Option<AdapterReport>,
    },
    Opened {
        generation: String,
    },
    OpenInterrupted {
        generation: String,
    },
    Prepared {
        transition: String,
        ok: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        refusal: Option<WorkerRetirementReason>,
    },
    Retired {
        transition: String,
        outcome: RetirementOutcome,
        #[serde(skip_serializing_if = "Option::is_none")]
        refusal: Option<WorkerRetirementReason>,
    },
    ResolvedTargets {
        attempt: u64,
        generation: String,
        targets: Option<Vec<target_resolution::Target>>,
    },
    AntigravityResponse {
        attempt: u64,
        generation: String,
        response: Option<serde_json::Value>,
    },
    Reconnected {
        attempt: u64,
        generation: String,
        reply: ReconnectReply,
    },
    Receipt {
        attempt: u64,
        generation: String,
        command: String,
        settlement: ReceiptSettlement,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum RetirementOutcome {
    Retired,
    Released,
    Unknown,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Install {
    version: u32,
    host_pid: u32,
    target: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    inspect: bool,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct AdapterReport {
    pub endpoint: Option<PathBuf>,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Status {
    pub delivery_pid: Option<u32>,
    pub running_fingerprint: Option<String>,
    pub delivery_ready: bool,
    pub recovery_pending: bool,
    pub receipt_intake_fault: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub admission: Option<Admission>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adapter: Option<AdapterReport>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub adapter_observation: Option<azami_plugin::worker::AdapterObservation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delivery_build: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub selected_image: Option<ImageStamp>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub(crate) struct ImageStamp(u64, u64, u64, i64, i64, i64, i64);

impl ImageStamp {
    pub(crate) fn read(path: &Path) -> Option<Self> {
        use std::os::unix::fs::MetadataExt;
        let file = std::fs::metadata(path).ok()?;
        Some(Self(
            file.dev(),
            file.ino(),
            file.len(),
            file.mtime(),
            file.mtime_nsec(),
            file.ctime(),
            file.ctime_nsec(),
        ))
    }
}

type AdapterObservation = Arc<Mutex<Option<azami_plugin::worker::AdapterObservation>>>;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum AdmissionState {
    AwaitingChild,
    StartRetrying,
    Connecting,
    ServerUnavailable,
    ServerIncompatible,
    PreparingObservations,
    ObservationSetupFailed,
    ChildReady,
    OriginMismatch,
    RetirementUnsupported,
    RetirementCheckWaiting,
    ReceiptAccessFailed,
    OpenNotSent,
    AwaitingConfirmation,
    ConfirmationTimedOut,
    ConfirmationFailed,
    Open,
    ChildDisconnected,
    ChildRecoveryFailed,
    ChildRecoveryExhausted,
    ActivationPending,
    Stopping,
}

impl AdmissionState {
    pub(crate) fn message(self) -> &'static str {
        match self {
            Self::AwaitingChild => "admission-awaiting-child",
            Self::StartRetrying => "admission-start-retrying",
            Self::Connecting => "admission-connecting",
            Self::ServerUnavailable => "admission-server-unavailable",
            Self::ServerIncompatible => "admission-server-incompatible",
            Self::PreparingObservations => "admission-preparing-observations",
            Self::ObservationSetupFailed => "admission-observation-failed",
            Self::ChildReady => "admission-child-ready",
            Self::OriginMismatch => "admission-origin-mismatch",
            Self::RetirementUnsupported => "admission-retirement-unsupported",
            Self::RetirementCheckWaiting => "admission-retirement-check-waiting",
            Self::ReceiptAccessFailed => "admission-receipt-failed",
            Self::OpenNotSent => "admission-open-not-sent",
            Self::AwaitingConfirmation => "admission-awaiting-confirmation",
            Self::ConfirmationTimedOut => "admission-confirmation-timeout",
            Self::ConfirmationFailed => "admission-confirmation-failed",
            Self::Open => "admission-open",
            Self::ChildDisconnected => "admission-child-disconnected",
            Self::ChildRecoveryFailed => "admission-child-recovery-failed",
            Self::ChildRecoveryExhausted => "admission-child-recovery-exhausted",
            Self::ActivationPending => "admission-activation-pending",
            Self::Stopping => "admission-stopping",
        }
    }
}

#[derive(Clone, Copy, Deserialize, Serialize)]
pub(crate) struct Admission {
    pub state: AdmissionState,
    last_change_unix_ms: u64,
}

impl Admission {
    fn new(state: AdmissionState) -> Self {
        let last_change_unix_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .ok()
            .and_then(|duration| duration.as_millis().try_into().ok())
            .unwrap_or_default();
        Self {
            state,
            last_change_unix_ms,
        }
    }
}

#[derive(Clone)]
struct AdmissionStatus(Arc<Mutex<Admission>>);

impl AdmissionStatus {
    fn new() -> Self {
        Self(Arc::new(Mutex::new(Admission::new(
            AdmissionState::AwaitingChild,
        ))))
    }

    fn record(&self, state: AdmissionState) {
        self.update(|_| state);
    }

    fn update(&self, change: impl FnOnce(AdmissionState) -> AdmissionState) {
        let mut current = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let state = change(current.state);
        if current.state != state {
            *current = Admission::new(state);
        }
    }

    fn snapshot(&self) -> Admission {
        *self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn observe(&self, progress: AdmissionProgress) {
        use AdmissionState as State;
        self.update(|previous| {
            if previous == State::ActivationPending {
                return previous;
            }
            match progress {
                AdmissionProgress::Connecting => State::Connecting,
                AdmissionProgress::ServerUnavailable => State::ServerUnavailable,
                AdmissionProgress::ServerIncompatible => State::ServerIncompatible,
                AdmissionProgress::RetirementCheckWaiting => State::RetirementCheckWaiting,
                // Keep the last actionable failure visible during another setup attempt.
                AdmissionProgress::PreparingObservations
                    if matches!(
                        previous,
                        State::ObservationSetupFailed
                            | State::RetirementUnsupported
                            | State::RetirementCheckWaiting
                            | State::OriginMismatch
                            | State::OpenNotSent
                            | State::ConfirmationTimedOut
                            | State::ConfirmationFailed
                    ) =>
                {
                    previous
                }
                AdmissionProgress::PreparingObservations => State::PreparingObservations,
                AdmissionProgress::ObservationSetupFailed => State::ObservationSetupFailed,
            }
        });
    }
}

struct HostStatus {
    delivery: Option<(u32, String)>,
    adapter: Option<AdapterReport>,
    adapter_observation: AdapterObservation,
    delivery_build: Option<String>,
    selected_image: Option<ImageStamp>,
    admission: AdmissionStatus,
    recovery_pending: bool,
    stopping: Option<Admission>,
}

impl HostStatus {
    fn new() -> Self {
        Self {
            delivery: None,
            adapter: None,
            adapter_observation: Arc::default(),
            delivery_build: None,
            selected_image: None,
            admission: AdmissionStatus::new(),
            recovery_pending: false,
            stopping: None,
        }
    }

    fn attach(&mut self, child: &DeliveryChild) {
        self.delivery = child
            .process
            .id()
            .map(|pid| (pid, child.fingerprint.clone()));
        self.admission = child.admission.clone();
        self.adapter = child.adapter.clone();
        self.adapter_observation = child.adapter_observation.clone();
        self.delivery_build = Some(child.build.clone());
        self.selected_image = child.selected_image;
    }

    fn snapshot(&self, intake_fault: &AtomicBool) -> Status {
        // Host shutdown takes precedence over further admission reports from the child.
        let admission = self.stopping.unwrap_or_else(|| self.admission.snapshot());
        let delivery_ready = self.delivery.is_some() && admission.state == AdmissionState::Open;
        Status {
            delivery_pid: self.delivery.as_ref().map(|(pid, _)| *pid),
            running_fingerprint: self
                .delivery
                .as_ref()
                .filter(|_| delivery_ready)
                .map(|(_, fingerprint)| fingerprint.clone()),
            delivery_ready,
            recovery_pending: self.recovery_pending,
            receipt_intake_fault: intake_fault.load(Ordering::Acquire),
            admission: Some(admission),
            adapter: self.adapter.clone().filter(|_| delivery_ready),
            adapter_observation: delivery_ready
                .then(|| {
                    self.adapter_observation
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .clone()
                })
                .flatten(),
            delivery_build: self.delivery.as_ref().and(self.delivery_build.clone()),
            selected_image: self.delivery.as_ref().and(self.selected_image),
        }
    }
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum InstallResult {
    Unchanged,
    Activated,
    Busy,
    TargetChanged,
    ChildUnavailable,
    ReplacementWaiting,
    ReplacementUnsupported,
    RetirementRefused {
        reason: WorkerRetirementReason,
        released: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum InstallOutcome {
    Unchanged,
    Switched,
    Unconfirmed,
    LeftStopped,
}

impl InstallOutcome {
    pub(crate) fn message(self) -> &'static str {
        match self {
            Self::Unchanged => "install-unchanged",
            Self::Switched => "install-switched",
            Self::Unconfirmed => "install-unconfirmed",
            Self::LeftStopped => "install-left-stopped",
        }
    }
}

async fn recv<T: DeserializeOwned>(
    stream: &mut (impl tokio::io::AsyncRead + Unpin),
) -> io::Result<T> {
    let size = stream.read_u32().await? as usize;
    if size == 0 || size > FRAME_LIMIT {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut bytes = vec![0; size];
    stream.read_exact(&mut bytes).await?;
    serde_json::from_slice(&bytes).map_err(io::Error::other)
}

fn encode_frame(value: &impl Serialize) -> io::Result<([u8; 4], Vec<u8>)> {
    let bytes = serde_json::to_vec(value).map_err(io::Error::other)?;
    if bytes.len() > FRAME_LIMIT {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let size = u32::try_from(bytes.len()).map_err(io::Error::other)?;
    Ok((size.to_be_bytes(), bytes))
}

async fn send<T: Serialize>(
    stream: &mut (impl tokio::io::AsyncWrite + Unpin),
    value: &T,
) -> io::Result<()> {
    write_frame(stream, encode_frame(value)?).await
}

async fn write_frame(
    stream: &mut (impl tokio::io::AsyncWrite + Unpin),
    (size, bytes): ([u8; 4], Vec<u8>),
) -> io::Result<()> {
    stream.write_all(&size).await?;
    stream.write_all(&bytes).await
}

struct Link<In> {
    writer: Option<OwnedWriteHalf>,
    lookup: Option<(Instant, io::Cursor<Vec<u8>>)>,
    incoming: mpsc::Receiver<In>,
    closed: watch::Receiver<bool>,
    reader: tokio::task::JoinHandle<()>,
}

impl<In: DeserializeOwned + Send + 'static> Link<In> {
    fn new(stream: UnixStream) -> Self {
        Self::new_filtered(stream, Some)
    }

    fn new_filtered(
        stream: UnixStream,
        mut filter: impl FnMut(In) -> Option<In> + Send + 'static,
    ) -> Self {
        let (mut reader, writer) = stream.into_split();
        let (queue, incoming) = mpsc::channel(4);
        let (close, closed) = watch::channel(false);
        let reader = tokio::spawn(async move {
            while let Ok(message) = recv(&mut reader).await {
                if let Some(message) = filter(message)
                    && queue.send(message).await.is_err()
                {
                    break;
                }
            }
            close.send_replace(true);
        });
        Self {
            writer: Some(writer),
            lookup: None,
            incoming,
            closed,
            reader,
        }
    }

    async fn send(&mut self, value: &impl Serialize) -> Result<(), Error> {
        let frame = encode_frame(value)?;
        // A timeout or cancellation may leave a partial frame in the peer's
        // reader. Dropping the write half makes that peer see EOF.
        let mut writer = self.writer.take().ok_or(Error::Protocol)?;
        // A control frame can overtake a lookup until its first byte is written.
        timeout(Duration::from_secs(2), async {
            if let Some((deadline, mut lookup)) =
                self.lookup.take_if(|(_, lookup)| lookup.position() != 0)
            {
                tokio::time::timeout_at(deadline, writer.write_all_buf(&mut lookup))
                    .await
                    .map_err(|_| Error::Timeout)??;
            }
            write_frame(&mut writer, frame).await.map_err(Error::from)
        })
        .await
        .map_err(|_| Error::Timeout)??;
        self.writer = Some(writer);
        Ok(())
    }

    fn try_send_hint(&mut self, value: &ToChild) -> Result<(), Error> {
        if matches!(&self.lookup, Some((_, frame)) if frame.position() != 0) {
            return Ok(());
        }
        let Ok((size, bytes)) = encode_frame(value) else {
            return Ok(());
        };
        let writer = self.writer.as_ref().ok_or(Error::Protocol)?;
        let frame = [io::IoSlice::new(&size), io::IoSlice::new(&bytes)];
        let error = match writer.try_write_vectored(&frame) {
            Ok(written) if written == size.len() + bytes.len() => return Ok(()),
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                ) =>
            {
                return Ok(());
            }
            Ok(_) => Error::Protocol,
            Err(error) => error.into(),
        };
        self.writer = None;
        self.reader.abort();
        Err(error)
    }

    #[cfg(test)]
    async fn next(&mut self, limit: Duration) -> Result<In, Error> {
        timeout(limit, self.incoming.recv())
            .await
            .map_err(|_| Error::Timeout)?
            .ok_or(Error::Protocol)
    }
}

impl<In> Drop for Link<In> {
    fn drop(&mut self) {
        self.reader.abort();
    }
}

pub(crate) fn fingerprint(path: &Path) -> io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    fingerprint_file(&mut file)
}

fn fingerprint_file(file: &mut std::fs::File) -> io::Result<String> {
    if !file.metadata()?.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    fingerprint_reader(file)
}

fn fingerprint_reader(mut input: impl io::Read) -> io::Result<String> {
    let mut digest = Sha256::new();
    let mut buffer = [0_u8; 8192];
    loop {
        match input.read(&mut buffer) {
            Ok(0) => break,
            Ok(count) => digest.update(&buffer[..count]),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        }
    }
    Ok(hex::encode(digest.finalize()))
}

fn nonce() -> io::Result<String> {
    let mut bytes = [0_u8; 24];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    Ok(hex::encode(bytes))
}

fn same_user(stream: &UnixStream) -> bool {
    // `peer_cred` also asks for the process ID, which macOS forgets when the peer exits.
    #[cfg(target_os = "macos")]
    let peer = nix::unistd::getpeereid(stream).map(|(uid, _)| uid.as_raw());
    #[cfg(not(target_os = "macos"))]
    let peer = stream.peer_cred().map(|peer| peer.uid());
    peer.is_ok_and(|uid| uid == nix::unistd::Uid::effective().as_raw())
}

pub(crate) struct Socket {
    listener: UnixListener,
    path: PathBuf,
}

impl Socket {
    // The legacy receipt socket lock already excludes a competing host.
    pub(crate) fn bind(path: PathBuf) -> Result<Self, Error> {
        match path.symlink_metadata() {
            Ok(meta)
                if meta.file_type().is_socket()
                    && meta.uid() == nix::unistd::Uid::effective().as_raw() =>
            {
                std::fs::remove_file(&path)?;
            }
            Ok(_) => return Err(Error::Protocol),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        let listener = UnixListener::bind(&path)?;
        let result = Self { listener, path };
        std::fs::set_permissions(&result.path, std::fs::Permissions::from_mode(0o600))?;
        Ok(result)
    }

    pub(crate) async fn accept(&self) -> Result<UnixStream, Error> {
        let (stream, _) = self.listener.accept().await?;
        if !same_user(&stream) {
            return Err(Error::Protocol);
        }
        Ok(stream)
    }

    /// Drop connections queued by a child that has been reaped. The next child
    /// must not be greeted through them.
    fn discard_waiting(&self) {
        while rustix::net::accept(&self.listener).is_ok() {}
    }
}

impl Drop for Socket {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

pub(crate) fn installer_socket(receipt: &Path) -> PathBuf {
    receipt.with_file_name("install.sock")
}

/// The caller has already verified the managed service definition and PID.
pub(crate) async fn install(
    receipt: &Path,
    host_pid: u32,
    executable: &Path,
) -> Result<InstallOutcome, Error> {
    let socket = installer_socket(receipt);
    let target = fingerprint(executable)?;
    let mut stream = match UnixStream::connect(socket).await {
        Ok(stream) => stream,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(InstallOutcome::Unconfirmed);
        }
        Err(error) => return Err(error.into()),
    };
    if !same_user(&stream) {
        return Err(Error::Protocol);
    }
    let request = Install {
        version: HOST_VERSION,
        host_pid,
        target,
        inspect: false,
    };
    timeout(ACTIVATE_BUDGET, async {
        send(&mut stream, &request).await?;
        let result: InstallResult = recv(&mut stream).await?;
        match result {
            InstallResult::Unchanged => Ok(InstallOutcome::Unchanged),
            InstallResult::Activated => Ok(InstallOutcome::Switched),
            InstallResult::Busy => Err(Error::Busy),
            InstallResult::TargetChanged => Err(Error::TargetChanged),
            InstallResult::ChildUnavailable => Err(Error::Refused),
            InstallResult::ReplacementWaiting => Err(Error::ReplacementWaiting),
            InstallResult::ReplacementUnsupported => Err(Error::ReplacementUnsupported),
            InstallResult::RetirementRefused { reason, released } => {
                Err(Error::RetirementRefused { reason, released })
            }
        }
    })
    .await
    .map_err(|_| Error::Timeout)?
}

pub(crate) async fn status(receipt: &Path, host_pid: u32) -> Option<Status> {
    timeout(Duration::from_millis(500), async {
        let mut stream = UnixStream::connect(installer_socket(receipt)).await.ok()?;
        if !same_user(&stream) {
            return None;
        }
        send(
            &mut stream,
            &Install {
                version: HOST_VERSION,
                host_pid,
                target: String::new(),
                inspect: true,
            },
        )
        .await
        .ok()?;
        recv(&mut stream).await.ok()
    })
    .await
    .ok()
    .flatten()
}

pub(crate) struct HostPlan {
    pub executable: PathBuf,
    pub config: Option<PathBuf>,
    pub state: PathBuf,
    pub environment: BTreeMap<String, String>,
    pub working_directory: PathBuf,
}

enum LocalReply {
    Reconnect(oneshot::Sender<ReconnectReply>),
    Targets(oneshot::Sender<Option<Vec<target_resolution::Target>>>),
    Antigravity(oneshot::Sender<Option<serde_json::Value>>),
}

impl LocalReply {
    fn pending(&self) -> bool {
        match self {
            Self::Reconnect(reply) => !reply.is_closed(),
            Self::Targets(reply) => !reply.is_closed(),
            Self::Antigravity(reply) => !reply.is_closed(),
        }
    }
}

type LocalReplies = BTreeMap<(String, u64), LocalReply>;

struct ReceiptFlight {
    claim: ReceiptClaim,
    deadline: Option<Instant>,
}

struct DeliveryChild {
    receipt: Option<ReceiptFlight>,
    reconnects: Arc<Mutex<LocalReplies>>,
    process: Child,
    // The selected executable can be replaced by its package manager. The
    // verified copy pins the exact content for the life of this child.
    _image: tempfile::TempDir,
    link: Link<FromChild>,
    identity: Option<ReceiptChild>,
    recovery_node: Option<String>,
    adapter: Option<AdapterReport>,
    adapter_observation: AdapterObservation,
    build: String,
    selected_image: Option<ImageStamp>,
    /// When this process first became ready. Reconnecting keeps it.
    ready_at: Option<Instant>,
    opened: bool,
    opening: bool,
    deferred_ready: Option<FromChild>,
    admission: AdmissionStatus,
    instance: String,
    fingerprint: String,
    committing: Option<Recovery>,
    /// The Server released this child's place to `committing`. Only its exit remains.
    retired: bool,
}

struct PinnedImage {
    directory: tempfile::TempDir,
    executable: PathBuf,
    selected_image: Option<ImageStamp>,
}

async fn pin_image(
    plan: &HostPlan,
    selected: &str,
    probe_budget: Duration,
) -> Result<PinnedImage, Error> {
    let directory = tempfile::tempdir_in(&plan.state)?;
    let executable = directory.path().join("azami");
    let selected_image = ImageStamp::read(&plan.executable);
    // The supervisor orders pinning and process creation. Provider commands
    // run in the delivery child, which cannot inherit this writer.
    std::fs::copy(&plan.executable, &executable)?;
    std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o500))?;
    if fingerprint(&executable)? != selected {
        return Err(Error::TargetChanged);
    }
    let selected_image =
        selected_image.filter(|stamp| Some(*stamp) == ImageStamp::read(&plan.executable));
    probe_child_version(&executable, probe_budget).await?;
    Ok(PinnedImage {
        directory,
        executable,
        selected_image,
    })
}

async fn probe_child_version(executable: &Path, budget: Duration) -> Result<(), Error> {
    let mut probe = Command::new(executable);
    probe
        .arg(PROBE)
        .env_clear()
        .env(CHILD_PROTOCOL, CHILD_VERSION.to_string())
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .kill_on_drop(true);
    let mut probe = probe.spawn()?;
    let mut output = Vec::new();
    let stdout = probe.stdout.take().ok_or(Error::Protocol)?;
    let passed = timeout(budget, async {
        stdout.take(128).read_to_end(&mut output).await?;
        probe.wait().await
    })
    .await
    .map_err(|_| Error::Timeout)??;
    if std::os::unix::process::ExitStatusExt::signal(&passed).is_some() {
        return Err(Error::ChildExited(passed));
    }
    if !passed.success() || output != format!("azami-managed-worker:{CHILD_VERSION}\n").as_bytes() {
        return Err(Error::ChildProtocolMismatch);
    }
    Ok(())
}

fn host_child_link(
    stream: UnixStream,
    observed: AdmissionStatus,
    incoming_reconnects: Arc<Mutex<LocalReplies>>,
    adapter_observation: AdapterObservation,
) -> Link<FromChild> {
    Link::new_filtered(stream, move |message| match message {
        FromChild::AdapterObservation { observation } => {
            *adapter_observation
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = observation;
            None
        }
        FromChild::Admission { progress } => {
            observed.observe(progress);
            None
        }
        FromChild::Reconnected {
            attempt,
            generation,
            reply,
        } => {
            if let Some(LocalReply::Reconnect(waiting)) = incoming_reconnects
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .remove(&(generation, attempt))
            {
                let _ = waiting.send(reply);
            }
            None
        }
        FromChild::ResolvedTargets {
            attempt,
            generation,
            targets,
        } => {
            if let Some(LocalReply::Targets(reply)) = incoming_reconnects
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .remove(&(generation, attempt))
            {
                let _ = reply.send(targets);
            }
            None
        }
        FromChild::AntigravityResponse {
            attempt,
            generation,
            response,
        } => {
            if let Some(LocalReply::Antigravity(reply)) = incoming_reconnects
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .remove(&(generation, attempt))
            {
                let _ = reply.send(response);
            }
            None
        }
        message => Some(message),
    })
}

async fn spawn_child(
    plan: &HostPlan,
    control: &Socket,
    selected: &str,
    image: PinnedImage,
    replacing: bool,
) -> Result<DeliveryChild, Error> {
    let token = nonce()?;
    let mut command = Command::new(&image.executable);
    command
        .args(["worker", "start"])
        .env_clear()
        .envs(&plan.environment)
        .current_dir(&plan.working_directory)
        .env(CHILD_TOKEN, &token)
        .env(CHILD_PROTOCOL, CHILD_VERSION.to_string())
        .env(CHILD_SOCKET, &control.path)
        .env(CHILD_ADMISSION_STATUS, "1")
        .env(CHILD_REPLACEMENT, if replacing { "1" } else { "0" })
        .stdin(Stdio::null());
    if let Some(config) = &plan.config {
        command.arg("--config").arg(config);
    }
    let mut process = command.spawn()?;
    let greeting = {
        let mut greeting = std::pin::pin!(timeout(START_BUDGET, async {
            let mut stream = control.accept().await?;
            let hello: Hello = recv(&mut stream).await?;
            if hello.version != CHILD_VERSION
                || hello.token != token
                || hello.fingerprint != selected
            {
                return Err(Error::Protocol);
            }
            Ok((stream, hello.build))
        }));
        tokio::select! {
            biased;
            greeting = &mut greeting => greeting,
            _ = process.wait() => {
                // The child may have connected just before it exited.
                timeout(CHILD_EXIT_GRACE, greeting).await.unwrap_or(Ok(Err(Error::Protocol)))
            }
        }
    };
    let (stream, build) = match greeting {
        Ok(Ok(greeting)) => greeting,
        result => {
            let error = match result {
                Ok(Err(error)) => {
                    // Prefer the exit status over the lost connection it caused.
                    match timeout(CHILD_EXIT_GRACE, process.wait()).await {
                        Ok(Ok(exit)) => Error::ChildExited(exit),
                        _ => error,
                    }
                }
                _ => Error::Timeout,
            };
            // No Open was sent. This child could not have submitted input.
            let _ = process.kill().await;
            control.discard_waiting();
            return Err(error);
        }
    };
    let admission = AdmissionStatus::new();
    let observed = admission.clone();
    let reconnects = Arc::<Mutex<LocalReplies>>::default();
    let incoming_reconnects = Arc::clone(&reconnects);
    let adapter_observation = Arc::default();
    Ok(DeliveryChild {
        receipt: None,
        reconnects,
        process,
        _image: image.directory,
        link: host_child_link(
            stream,
            observed,
            incoming_reconnects,
            Arc::clone(&adapter_observation),
        ),
        identity: None,
        recovery_node: None,
        adapter: None,
        adapter_observation,
        build,
        selected_image: image.selected_image,
        ready_at: None,
        opened: false,
        opening: false,
        deferred_ready: None,
        admission,
        instance: token,
        fingerprint: selected.to_owned(),
        committing: None,
        retired: false,
    })
}

#[derive(Debug, PartialEq, Eq)]
enum OpenOutcome {
    Opened,
    Interrupted,
}

impl DeliveryChild {
    /// Whether this child ran long enough to allow another recovery after it.
    fn steady(&self) -> bool {
        self.ready_at
            .is_some_and(|ready| ready.elapsed() >= STEADY_CHILD)
    }

    async fn begin_open(
        &mut self,
        context: &Activation<'_>,
        message: FromChild,
        replacing: bool,
    ) -> Result<(), Error> {
        if self.committing.is_some() || *context.stop.borrow() {
            return Err(Error::Refused);
        }
        if self.opening {
            return Err(self.reject_open(context.receipts));
        }
        let (receipts, origin) = (context.receipts, context.origin);
        let FromChild::Ready {
            origin: peer_origin,
            node,
            generation,
            retirement_ready,
            adapter,
        } = message
        else {
            return Err(Error::Protocol);
        };
        self.detach(receipts);
        if peer_origin != origin {
            if self.recovery_node.is_some() {
                self.reject_open(receipts);
            } else {
                self.admission.record(AdmissionState::OriginMismatch);
                self.decline_open(generation).await;
            }
            return Err(Error::ChildOriginMismatch);
        }
        if self
            .recovery_node
            .as_ref()
            .is_some_and(|expected| expected != &node)
        {
            self.reject_open(receipts);
            return Err(Error::RecoveryNode(RecoveryNodeError::Mismatch));
        }
        if replacing && !retirement_ready {
            self.admission.record(AdmissionState::RetirementUnsupported);
            self.decline_open(generation).await;
            return Err(Error::ReplacementUnsupported);
        }
        self.admission.record(AdmissionState::ChildReady);
        self.ready_at.get_or_insert_with(Instant::now);
        let identity = ReceiptChild {
            origin: origin.to_owned(),
            node,
            instance: self.instance.clone(),
            generation: generation.clone(),
        };
        if let Err(error) = receipts.attach_with_pid(identity.clone(), self.process.id()) {
            self.admission.record(AdmissionState::ReceiptAccessFailed);
            self.decline_open(generation).await;
            return Err(error.into());
        }
        self.identity = Some(identity);
        self.adapter = adapter;
        self.opening = true;
        self.admission.record(AdmissionState::AwaitingConfirmation);
        if let Err(error) = self.link.send(&ToChild::Open { generation }).await {
            self.detach(receipts);
            self.admission.record(AdmissionState::OpenNotSent);
            return Err(error);
        }
        Ok(())
    }

    fn finish_open(
        &mut self,
        context: &Activation<'_>,
        message: FromChild,
    ) -> Result<OpenOutcome, Error> {
        let (generation, outcome) = match message {
            FromChild::Opened { generation } => (generation, OpenOutcome::Opened),
            FromChild::OpenInterrupted { generation } => (generation, OpenOutcome::Interrupted),
            _ => return Err(self.reject_open(context.receipts)),
        };
        if !self.opening
            || self
                .identity
                .as_ref()
                .is_none_or(|identity| identity.generation != generation)
        {
            return Err(self.reject_open(context.receipts));
        }
        self.opening = false;
        if outcome == OpenOutcome::Interrupted {
            self.detach(context.receipts);
            self.admission.record(AdmissionState::ChildDisconnected);
            return Ok(outcome);
        }
        self.opened = true;
        let mut status = context
            .status
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if status.delivery.as_ref().map(|(pid, _)| *pid) == self.process.id() {
            status.adapter = self.adapter.clone();
        }
        self.admission.record(AdmissionState::Open);
        Ok(outcome)
    }

    fn reject_open(&mut self, receipts: &ReceiptHost) -> Error {
        self.link.writer = None;
        self.link.lookup = None;
        self.link.reader.abort();
        self.detach(receipts);
        self.admission.record(AdmissionState::ConfirmationFailed);
        Error::Protocol
    }

    async fn decline_open(&mut self, generation: String) {
        let _ = self.link.send(&ToChild::DeclineOpen { generation }).await;
    }

    fn owns_generation(&self, generation: &str) -> bool {
        self.opened
            && self.committing.is_none()
            && self
                .identity
                .as_ref()
                .is_some_and(|identity| identity.generation == generation)
    }

    fn detach(&mut self, receipts: &ReceiptHost) {
        self.receipt = None;
        // A lookup that started on the wire must finish before the next frame.
        drop(self.link.lookup.take_if(|(_, frame)| frame.position() == 0));
        self.reconnects
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clear();

        self.opened = false;
        self.opening = false;
        self.adapter = None;
        if let Some(identity) = self.identity.take() {
            receipts.detach(&identity);
        }
    }

    fn disconnect(&mut self, receipts: &ReceiptHost) {
        self.detach(receipts);
        self.admission.update(|previous| match previous {
            AdmissionState::Open
            | AdmissionState::AwaitingConfirmation
            | AdmissionState::AwaitingChild
            | AdmissionState::Connecting
            | AdmissionState::PreparingObservations => AdmissionState::ChildDisconnected,
            other => other,
        });
    }

    async fn stop(&mut self, wait_budget: Duration) {
        let _ = self.link.send(&ToChild::Stop).await;
        if !matches!(timeout(wait_budget, self.process.wait()).await, Ok(Ok(_))) {
            emit(
                Priority::Important,
                format_args!("Managed Worker is still waiting for its delivery child to stop"),
            );
        }
        // Keep the host and its receipt listener alive after the wait
        // budget expires. Only a reaped child permits cleanup.
        while self.process.wait().await.is_err() {
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    }

    async fn start_receipt(&mut self, context: &Activation<'_>) -> Result<Option<Instant>, Error> {
        if !self.opened
            || self.committing.is_some()
            || self.receipt.is_some()
            || *context.stop.borrow()
        {
            return Ok(None);
        }
        let Some(identity) = self.identity.as_ref() else {
            return Ok(None);
        };
        let Some(claim) = context.receipts.claim(identity)? else {
            return Ok(None);
        };
        self.link
            .send(&ToChild::Receipt {
                attempt: claim.attempt(),
                generation: identity.generation.clone(),
                receipt: Box::new(ReceiptPayload::from_request(claim.request())?),
            })
            .await?;
        let deadline = Instant::now() + RECEIPT_REPLY_BUDGET;
        self.receipt = Some(ReceiptFlight {
            claim,
            deadline: Some(deadline),
        });
        Ok(Some(deadline))
    }

    fn expire_receipt(&mut self, receipts: &ReceiptHost) -> Result<(), Error> {
        if let Some(ReceiptFlight { claim, deadline }) = self.receipt.as_mut()
            && deadline.take().is_some()
        {
            // The spool can retry, but the child still owns this wire slot.
            receipts.confirm_classified(claim, ReceiptSettlement::Retained)?;
        }
        Ok(())
    }

    fn settle_receipt(
        &mut self,
        receipts: &ReceiptHost,
        message: FromChild,
    ) -> Result<Option<bool>, Error> {
        let FromChild::Receipt {
            attempt,
            generation,
            command,
            settlement,
        } = message
        else {
            return Err(Error::Protocol);
        };
        if self
            .identity
            .as_ref()
            .is_none_or(|identity| identity.generation != generation)
        {
            return Ok(None);
        }
        let Some(ReceiptFlight { claim, deadline }) = self.receipt.take_if(|flight| {
            flight.claim.attempt() == attempt && flight.claim.request().command_id == command
        }) else {
            return Ok(None);
        };
        if deadline.is_none() {
            return Ok(Some(false));
        }
        match receipts.confirm_classified(&claim, settlement) {
            Ok(_) => Ok(Some(true)),
            Err(ReceiptHostError::Store(error)) => {
                emit(
                    Priority::Important,
                    format_args!("Could not settle the local Receipt, will retry: {error}"),
                );
                receipts.confirm_classified(&claim, ReceiptSettlement::Retained)?;
                Ok(Some(false))
            }
            Err(error) => Err(error.into()),
        }
    }
}

fn publish_record(plan: &HostPlan, pending: tempfile::NamedTempFile) -> io::Result<()> {
    pending.persist(plan.state.join("activation.json"))?;
    std::fs::File::open(&plan.state)?.sync_all()
}

async fn forward_one(child: &mut DeliveryChild, context: &Activation<'_>) -> Result<bool, Error> {
    let Some(deadline) = child.start_receipt(context).await? else {
        return Ok(false);
    };
    match tokio::select! {
        biased;
        () = stopping(&context.stop) => return Err(Error::Stopping),
        result = tokio::time::timeout_at(deadline, async {
            loop {
                match child.link.incoming.recv().await {
                    Some(message @ FromChild::Receipt { .. }) => {
                        if let Some(settled) = child.settle_receipt(context.receipts, message)? {
                            return Ok(settled);
                        }
                    }
                    Some(ready @ FromChild::Ready { .. }) => {
                        // The ordinary receive loop owns opening this generation.
                        child.deferred_ready = Some(ready);
                        return Ok(false);
                    }
                    _ => return Err(Error::Protocol),
                }
            }
        }) => result,
    } {
        Ok(result) => result,
        Err(_) => {
            child.expire_receipt(context.receipts)?;
            Ok(false)
        }
    }
}

struct Recovery {
    transition: String,
    target: String,
    old: ReceiptChild,
}

impl Recovery {
    fn save(&self, plan: &HostPlan, phase: &str) -> io::Result<()> {
        publish_record(plan, self.stage(plan, phase)?)
    }

    fn stage(&self, plan: &HostPlan, phase: &str) -> io::Result<tempfile::NamedTempFile> {
        use std::io::Write as _;
        let mut pending = tempfile::NamedTempFile::new_in(&plan.state)?;
        serde_json::to_writer(
            &mut pending,
            &serde_json::json!({
                "version": HOST_VERSION, "host": std::process::id(), "transition": self.transition,
                "phase": phase, "target": self.target, "origin": self.old.origin,
                "node": self.old.node, "child": self.old.instance, "generation": self.old.generation
            }),
        )
        .map_err(io::Error::other)?;
        pending.flush()?;
        pending.as_file().sync_all()?;
        Ok(pending)
    }
}

async fn replace_child(
    child: &mut Option<DeliveryChild>,
    recovery: &mut Option<Recovery>,
    context: &Activation<'_>,
    image: Option<PinnedImage>,
) -> Result<InstallResult, Error> {
    let plan = context.plan;
    let committed = recovery.as_ref().ok_or(Error::Refused)?;
    if fingerprint(&plan.executable)? != committed.target {
        return Ok(InstallResult::TargetChanged);
    }
    committed.save(plan, "dispatching")?;
    let image = match image {
        Some(image) => image,
        // The old child is gone, so nothing delivers while this waits.
        None => tokio::select! {
            biased;
            () = stopping(&context.stop) => return Err(Error::Stopping),
            image = pin_image(plan, &committed.target, START_BUDGET) => image?,
        },
    };
    if *context.stop.borrow() {
        return Err(Error::Stopping);
    }
    let next = spawn_child(plan, context.child_socket, &committed.target, image, true).await?;
    // Record the handle before opening admission or awaiting readiness.
    let next = child.insert(next);
    context
        .status
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .attach(next);
    let readiness = await_replacement_ready(next, context).await?;
    if readiness != InstallResult::Activated {
        return Ok(readiness);
    }
    context.complete_recovery(recovery)?;
    Ok(InstallResult::Activated)
}

/// When to start a missing child, and how long to wait after another failure.
struct ChildRetry {
    at: Instant,
    delay: Duration,
}

impl ChildRetry {
    fn now() -> Self {
        Self {
            at: Instant::now(),
            delay: START_RETRY_MIN,
        }
    }
}

struct PendingChildRecovery {
    fingerprint: String,
    admission: AdmissionStatus,
    retry: ChildRetry,
}

async fn recover_exited_child(
    fingerprint: &str,
    context: &Activation<'_>,
    requests: &mpsc::Receiver<(Install, UnixStream)>,
) -> Result<Option<DeliveryChild>, Error> {
    let node = context
        .receipts
        .selected_node()
        .ok_or(Error::RecoveryNode(RecoveryNodeError::Unknown))?;
    let plan = context.plan;
    let image = tokio::select! {
        biased;
        () = stopping(&context.stop) => return Ok(None),
        image = pin_image(plan, fingerprint, START_BUDGET) => image,
    };
    #[cfg(test)]
    tests::pause_recovery_at(tests::RecoveryCheckpoint::ImageVerified).await;
    // An installer request queued during image verification takes precedence.
    if *context.stop.borrow() || !requests.is_empty() {
        return Ok(None);
    }
    let image = image?;
    if image.selected_image.is_none() || image.selected_image != ImageStamp::read(&plan.executable)
    {
        return Err(Error::TargetChanged);
    }
    emit(
        Priority::Important,
        format_args!("Attempting managed Worker delivery child recovery."),
    );
    // The receive loop handles Ready and Open for this child just as it does at startup.
    let mut next = spawn_child(plan, context.child_socket, fingerprint, image, false).await?;
    next.recovery_node = Some(node);
    Ok(Some(next))
}

async fn await_replacement_ready(
    next: &mut DeliveryChild,
    context: &Activation<'_>,
) -> Result<InstallResult, Error> {
    let deadline = Instant::now() + START_BUDGET;
    loop {
        // This deadline bounds the installer reply. The host continues to
        // own the generation until the child answers or its link closes.
        let message = tokio::select! {
            biased;
            () = stopping(&context.stop) => return Err(Error::Stopping),
            result = tokio::time::timeout_at(deadline, next.link.incoming.recv()) => match result {
                Ok(Some(message)) => message,
                Ok(None) => {
                    next.disconnect(context.receipts);
                    return Err(Error::Protocol);
                }
                Err(_) => return Ok(InstallResult::ReplacementWaiting),
            },
        };
        match message {
            ready @ FromChild::Ready { .. } => match next.begin_open(context, ready, true).await {
                Ok(()) => {}
                Err(Error::ReplacementUnsupported) => {
                    return Ok(InstallResult::ReplacementUnsupported);
                }
                Err(error) => return Err(error),
            },
            reply @ (FromChild::Opened { .. } | FromChild::OpenInterrupted { .. }) => {
                return Ok(match next.finish_open(context, reply)? {
                    OpenOutcome::Opened => InstallResult::Activated,
                    OpenOutcome::Interrupted => InstallResult::ReplacementWaiting,
                });
            }
            message @ FromChild::Receipt { .. } => {
                next.settle_receipt(context.receipts, message)?;
            }
            _ => return Err(next.reject_open(context.receipts)),
        }
    }
}

struct Activation<'a> {
    plan: &'a HostPlan,
    child_socket: &'a Socket,
    receipts: &'a ReceiptHost,
    origin: &'a str,
    intake_fault: &'a AtomicBool,
    status: &'a Mutex<HostStatus>,
    stop: watch::Receiver<bool>,
}

impl Activation<'_> {
    /// Report `error` and wait longer before the next attempt.
    fn postpone_start(&self, retry: ChildRetry, error: &Error) -> ChildRetry {
        self.record_start(AdmissionState::StartRetrying);
        emit(
            Priority::Important,
            format_args!(
                "Managed Worker delivery child did not start: {error}. Trying again in {} seconds.",
                retry.delay.as_secs()
            ),
        );
        ChildRetry {
            at: Instant::now() + retry.delay,
            delay: next_start_delay(retry.delay),
        }
    }

    /// Record the state of a host that has no child.
    fn record_start(&self, state: AdmissionState) {
        self.status
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .admission
            .record(state);
    }

    /// Decide what follows an attempt that left no child after the old one
    /// retired: wait for the machine, or report that delivery stopped.
    fn follow_up_replacement(
        &self,
        child: Option<&DeliveryChild>,
        recovery: Option<&Recovery>,
        result: &Result<InstallResult, Error>,
        pending: &mut Option<ChildRetry>,
    ) {
        if child.is_some() || recovery.is_none() {
            *pending = None;
            return;
        }
        let error = match result {
            // The installer was turned away, or the operator stopped the service.
            Ok(InstallResult::ChildUnavailable) | Err(Error::Stopping) => return,
            Ok(_) => &Error::TargetChanged,
            Err(error) => error,
        };
        let retry = pending.take().unwrap_or_else(ChildRetry::now);
        if error.start_can_recover() {
            *pending = Some(self.postpone_start(retry, error));
            return;
        }
        self.record_start(AdmissionState::ChildRecoveryFailed);
        emit(
            Priority::Important,
            format_args!(
                "Managed Worker replacement did not start: {error}. Run azami worker restart."
            ),
        );
    }

    fn complete_recovery(&self, recovery: &mut Option<Recovery>) -> io::Result<()> {
        if let Some(pending) = recovery.as_ref() {
            pending.save(self.plan, "complete")?;
            *recovery = None;
            self.status
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .recovery_pending = false;
        }
        Ok(())
    }

    fn observe_open(
        &self,
        child: &mut DeliveryChild,
        message: FromChild,
        recovery: &mut Option<Recovery>,
    ) {
        match child.finish_open(self, message) {
            Ok(OpenOutcome::Opened) => {
                if let Err(error) = self.complete_recovery(recovery) {
                    emit(
                        Priority::Important,
                        format_args!(
                            "Managed Worker activation completion could not be saved: {error}"
                        ),
                    );
                }
            }
            Ok(OpenOutcome::Interrupted) => {}
            Err(error) => emit(
                Priority::Important,
                format_args!("Managed Worker delivery admission could not be verified: {error}"),
            ),
        }
    }

    fn mark_stopping(&self) {
        self.status
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .stopping
            .get_or_insert_with(|| Admission::new(AdmissionState::Stopping));
    }
}

async fn finish_retirement(
    transition: &str,
    (outcome, refusal): (RetirementOutcome, Option<WorkerRetirementReason>),
    child: &mut Option<DeliveryChild>,
    recovery: &mut Option<Recovery>,
    context: &Activation<'_>,
    image: Option<PinnedImage>,
) -> Result<InstallResult, Error> {
    let current = child.as_mut().ok_or(Error::Protocol)?;
    if !current
        .committing
        .as_ref()
        .is_some_and(|pending| pending.transition == transition)
    {
        return Err(Error::Protocol);
    }
    match outcome {
        RetirementOutcome::Unknown => return Err(Error::Refused),
        RetirementOutcome::Released => {
            current.committing = None;
            current.opened = true;
            let mut status = context
                .status
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            current.admission.record(AdmissionState::Open);
            status.recovery_pending = false;
            return Ok(refusal.map_or(InstallResult::Busy, |reason| {
                InstallResult::RetirementRefused {
                    reason,
                    released: true,
                }
            }));
        }
        RetirementOutcome::Retired => {}
    }
    // A child that exits later still hands over to its replacement.
    current.retired = true;
    current.detach(context.receipts);
    let exit = timeout(EXIT_BUDGET, current.process.wait())
        .await
        .map_err(|_| Error::Timeout)??;
    *recovery = current.committing.take();
    *child = None;
    context
        .status
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .delivery = None;
    if !exit.success() {
        return Err(Error::Refused);
    }
    replace_child(child, recovery, context, image).await
}

fn installer_present(installer: &UnixStream) -> bool {
    use rustix::net::{RecvFlags, recv};

    let mut byte = [0];
    // The installer sends exactly one frame and then waits for a reply.
    // Peek at the socket itself even if the reactor has yet to report EOF.
    installer_waiting(|| recv(installer, &mut byte, RecvFlags::PEEK | RecvFlags::DONTWAIT))
}

fn installer_waiting(peek: impl FnMut() -> rustix::io::Result<(usize, usize)>) -> bool {
    matches!(
        rustix::io::retry_on_intr(peek),
        Err(rustix::io::Errno::AGAIN)
    )
}

async fn installer_gone(installer: &UnixStream) {
    let mut byte = [0];
    while installer.readable().await.is_ok()
        && matches!(installer.try_read(&mut byte), Err(error) if error.kind() == io::ErrorKind::WouldBlock)
    {
    }
}

async fn stopping(stop: &watch::Receiver<bool>) {
    let mut stop = stop.clone();
    let _ = stop.wait_for(|stopping| *stopping).await;
}

async fn activate(
    request: Install,
    installer: &UnixStream,
    child: &mut Option<DeliveryChild>,
    recovery: &mut Option<Recovery>,
    context: &Activation<'_>,
) -> Result<InstallResult, Error> {
    let Activation {
        plan,
        receipts,
        intake_fault,
        ..
    } = *context;
    if request.version != HOST_VERSION || request.host_pid != std::process::id() {
        return Err(Error::Protocol);
    }
    let Some(current) = child.as_mut() else {
        if let Some(pending) = recovery.as_mut()
            && receipts.check_intake().is_ok()
            && fingerprint(&plan.executable)? == request.target
        {
            // The old child is gone, so a newer selection simply takes its place.
            pending.target = request.target;
            return replace_child(child, recovery, context, None).await;
        }
        return Ok(InstallResult::ChildUnavailable);
    };
    if current.committing.is_some() {
        return Ok(InstallResult::ChildUnavailable);
    }
    if recovery.is_some() && !current.opened {
        return Ok(match current.admission.snapshot().state {
            AdmissionState::RetirementUnsupported => InstallResult::ReplacementUnsupported,
            _ => InstallResult::ReplacementWaiting,
        });
    }
    context.complete_recovery(recovery)?;
    if request.target == current.fingerprint {
        return Ok(if current.opened {
            InstallResult::Unchanged
        } else {
            InstallResult::ChildUnavailable
        });
    }
    if !current.opened || current.deferred_ready.is_some() {
        return Ok(InstallResult::Busy);
    }
    if intake_fault.load(Ordering::Acquire) || receipts.check_intake().is_err() {
        return Ok(InstallResult::Busy);
    }
    if fingerprint(&plan.executable)? != request.target {
        return Ok(InstallResult::TargetChanged);
    }
    let Some(identity) = current.identity.clone() else {
        return Ok(InstallResult::ChildUnavailable);
    };
    let image = match tokio::select! {
        biased;
        () = stopping(&context.stop) => return Err(Error::Stopping),
        () = installer_gone(installer) => return Err(Error::InstallerDisconnected),
        image = pin_image(plan, &request.target, ACTIVATION_PROBE_BUDGET) => image,
    } {
        Ok(image) => image,
        Err(Error::TargetChanged) => return Ok(InstallResult::TargetChanged),
        Err(error) => {
            emit(
                Priority::Important,
                format_args!("Managed Worker replacement image could not be verified: {error}"),
            );
            return Ok(InstallResult::ChildUnavailable);
        }
    };
    let transition = nonce()?;
    current
        .link
        .send(&ToChild::Prepare {
            transition: transition.clone(),
            generation: identity.generation.clone(),
        })
        .await?;
    let (prepared, refusal) = tokio::select! {
        biased;
        () = stopping(&context.stop) => return Err(Error::Stopping),
        () = installer_gone(installer) => return Err(Error::InstallerDisconnected),
        result = timeout(DRAIN_BUDGET, async {
            loop {
                match next_activation_message(current, receipts).await? {
                    FromChild::Prepared { transition: id, ok, refusal } if id == transition => break Ok((ok, refusal)),
                    FromChild::Prepared { .. } => {}
                    ready @ FromChild::Ready { .. } => {
                        current.deferred_ready = Some(ready);
                        break Ok((false, None));
                    }
                    _ => break Err(Error::Protocol),
                }
            }
        }) => result.map_err(|_| Error::Timeout)??,
    };
    if !prepared {
        return Ok(refusal.map_or(InstallResult::Busy, |reason| {
            InstallResult::RetirementRefused {
                reason,
                released: false,
            }
        }));
    }
    if intake_fault.load(Ordering::Acquire) || fingerprint(&plan.executable)? != request.target {
        // The controlled preparation expires without Commit.
        return Ok(InstallResult::TargetChanged);
    }
    let committed = Recovery {
        transition: transition.clone(),
        target: request.target,
        old: identity,
    };
    // A small bounded flush gives the last accepted delivery a chance to
    // settle before the server proves its reservation fence.
    let _ = forward_one(current, context).await?;
    if current.deferred_ready.is_some()
        || current.identity.as_ref() != Some(&committed.old)
        || intake_fault.load(Ordering::Acquire)
        || receipts.check_intake().is_err()
    {
        return Ok(InstallResult::Busy);
    }
    let record = committed.stage(plan, "committed")?;
    if *context.stop.borrow() {
        return Err(Error::Stopping);
    }
    if !installer_present(installer) {
        return Err(Error::InstallerDisconnected);
    }
    // Publish the staged commit immediately after verifying the installer.
    // From this point the host owns observing the result of the transition.
    publish_record(plan, record)?;
    current.committing = Some(committed);
    current.opened = false;
    {
        let mut status = context
            .status
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        current.admission.record(AdmissionState::ActivationPending);
        status.recovery_pending = true;
    }
    current
        .link
        .send(&ToChild::Commit {
            transition: transition.clone(),
        })
        .await?;
    let FromChild::Retired {
        transition: id,
        outcome,
        refusal,
    } = timeout(EXIT_BUDGET, next_activation_message(current, receipts))
        .await
        .map_err(|_| Error::Timeout)??
    else {
        return Err(Error::Protocol);
    };
    finish_retirement(
        &id,
        (outcome, refusal),
        child,
        recovery,
        context,
        Some(image),
    )
    .await
}

async fn next_activation_message(
    child: &mut DeliveryChild,
    receipts: &ReceiptHost,
) -> Result<FromChild, Error> {
    loop {
        let message = child.link.incoming.recv().await.ok_or(Error::Protocol)?;
        if !matches!(message, FromChild::Receipt { .. }) {
            return Ok(message);
        }
        child.settle_receipt(receipts, message)?;
    }
}

fn parse_host_origin(origin: &str) -> Result<String, Error> {
    azami_config::canonical_worker_origin(origin).ok_or(Error::Protocol)
}

struct SessionStartHint {
    generation: String,
    frame: ToChild,
}

enum LocalSeatRequest {
    Continuation(VerifiedContinuationUse),
    Reconnect(VerifiedReconnect, oneshot::Sender<ReconnectReply>),
    Antigravity {
        generation: String,
        pid: u32,
        expires: Duration,
        invocation: azami_agent_runtime::agy::NoticeInvocation,
        reply: oneshot::Sender<Option<serde_json::Value>>,
    },
}

struct TargetLookup {
    generation: String,
    request: target_resolution::Request,
    reply: oneshot::Sender<Option<Vec<target_resolution::Target>>>,
    queued_slot: Arc<OwnedSemaphorePermit>,
}

#[derive(Clone)]
struct TargetLookups {
    requests: mpsc::UnboundedSender<TargetLookup>,
    slots: Arc<Semaphore>,
}

impl TargetLookups {
    fn new() -> (Self, mpsc::UnboundedReceiver<TargetLookup>) {
        let (requests, received) = mpsc::unbounded_channel();
        (
            Self {
                requests,
                slots: Arc::new(Semaphore::new(8)),
            },
            received,
        )
    }

    fn enqueue(&self, generation: String, request: target_resolution::Request, peer: UnixStream) {
        let deadline = Instant::now() + target_resolution::BUDGET;
        let Self { requests, slots } = self.clone();
        tokio::spawn(async move {
            let outcome = tokio::time::timeout_at(deadline, async move {
                // Keep queued requests bounded even if the host is busy. Once
                // forwarded, the caller owns the slot until completion or expiry.
                let slot = Arc::new(slots.acquire_owned().await.ok()?);
                let (reply, result) = oneshot::channel();
                requests
                    .send(TargetLookup {
                        generation,
                        request,
                        reply,
                        queued_slot: Arc::clone(&slot),
                    })
                    .ok()?;
                let targets = result.await.ok().flatten();
                drop(slot);
                targets
            })
            .await;
            match outcome {
                Ok(Some(targets)) => target_resolution::reply(peer, targets).await,
                Err(_) => target_resolution::reply_expired(peer).await,
                Ok(None) => {}
            }
        });
    }
}

pub(crate) async fn run_host(
    plan: HostPlan,
    receipt_path: &Path,
    listener: Listener,
    store: ReceiptStore,
    origin: &str,
    provider: Option<Arc<azami_worker::claude::ClaudeHost>>,
    shutdown: impl Future<Output = ()>,
) -> Result<(), Error> {
    let origin = parse_host_origin(origin)?;
    let installer = Socket::bind(installer_socket(receipt_path))?;
    let child_socket = Socket::bind(receipt_path.with_file_name("child.sock"))?;
    let receipts = Arc::new(ReceiptHost::new(store)?);
    let intake_fault = Arc::new(AtomicBool::new(false));
    let status = Arc::new(Mutex::new(HostStatus::new()));
    let (installs, mut requests) = mpsc::channel(1);
    let control_task = {
        let intake_fault = Arc::clone(&intake_fault);
        let status = Arc::clone(&status);
        tokio::spawn(
            async move { serve_control(&installer, &installs, &status, &intake_fault).await },
        )
    };
    let (uses, mut continuation_uses) = mpsc::channel::<LocalSeatRequest>(8);
    let (lookups, mut target_lookups) = TargetLookups::new();
    let (hints, mut session_starts) = mpsc::channel(8);
    let observation_task = provider.clone().map(|provider| {
        tokio::spawn(async move {
            loop {
                if let Ok(mut observation) = provider.observe().await {
                    while observation.updates.next().await.is_ok() {}
                }
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
        })
    });
    let receipt_task = {
        let receipts = Arc::clone(&receipts);
        let fault = Arc::clone(&intake_fault);
        tokio::spawn(inherit_sink(async move {
            let continuation = ContinuationIngress::default();
            loop {
                match receipts
                    .receive_with_use(
                        &listener,
                        provider.as_deref().map(|host| host as &dyn WorkerHost),
                        Duration::from_millis(600),
                        |report, peer, child| match (report, provider.clone()) {
                            (LocalHookReport::Use(report), Some(provider)) => {
                                if let Some((target, session)) = report.session_start_hint(&peer) {
                                    let _ = hints.try_send(SessionStartHint {
                                        generation: child.generation,
                                        frame: ToChild::SessionStart {
                                            target: target.to_owned(),
                                            session: session.to_owned(),
                                        },
                                    });
                                    tokio::spawn(async move {
                                        let mut peer = peer;
                                        azami_worker::hook_receipts::acknowledge_use(&mut peer)
                                            .await;
                                    });
                                    return;
                                }
                                let uses = uses.clone();
                                let local_starts = hints.clone();
                                let local_generation = child.generation.clone();
                                continuation.receive(
                                    report,
                                    peer,
                                    provider,
                                    child.generation.to_string(),
                                    move |observation| async move {
                                        let _ = local_starts.try_send(SessionStartHint {
                                            generation: local_generation,
                                            frame: ToChild::LocalSessionStart(observation),
                                        });
                                    },
                                    move |evidence, deadline| async move {
                                        let prompt = evidence.prompt_id().to_owned();
                                        let send =
                                            uses.send(LocalSeatRequest::Continuation(evidence));
                                        if !matches!(
                                            tokio::time::timeout_at(deadline, send).await,
                                            Ok(Ok(()))
                                        ) {
                                            report_discard(&prompt, "relay_wait_expired");
                                        }
                                    },
                                );
                            }
                            (LocalHookReport::Reconnect(request), Some(provider)) => {
                                let uses = uses.clone();
                                tokio::spawn(async move {
                                    let result = match VerifiedReconnect::capture(
                                        request,
                                        &peer,
                                        provider.as_ref(),
                                        child.generation,
                                    )
                                    .await
                                    {
                                        Ok(proof) => {
                                            let (send, receive) = oneshot::channel();
                                            if uses
                                                .try_send(LocalSeatRequest::Reconnect(proof, send))
                                                .is_ok()
                                            {
                                                timeout(REQUEST_BUDGET, receive)
                                                    .await
                                                    .ok()
                                                    .and_then(Result::ok)
                                                    .unwrap_or(ReconnectReply::CannotConfirm)
                                            } else {
                                                ReconnectReply::WorkerUnavailable
                                            }
                                        }
                                        Err(result) => result,
                                    };
                                    reconnect_reply(peer, result).await;
                                });
                            }
                            (LocalHookReport::ResolveTargets(request), _) => {
                                lookups.enqueue(child.generation, request, peer);
                            }
                            (LocalHookReport::Antigravity(invocation, expires), _) => {
                                if let Some(pid) =
                                    azami_worker::hook_receipts::local_caller_pid(&peer)
                                    && let Some(deadline) =
                                        azami_worker::hook_receipts::antigravity_hook_deadline(
                                            expires,
                                        )
                                {
                                    let (reply, receive) = oneshot::channel();
                                    if uses
                                        .try_send(LocalSeatRequest::Antigravity {
                                            generation: child.generation,
                                            pid,
                                            expires,
                                            invocation,
                                            reply,
                                        })
                                        .is_ok()
                                    {
                                        tokio::spawn(async move {
                                            if let Ok(Ok(Some(response))) =
                                                tokio::time::timeout_at(deadline, receive).await
                                            {
                                                let mut peer = peer;
                                                let _ = tokio::time::timeout_at(
                                                    deadline,
                                                    azami_worker::antigravity::write_response(
                                                        &mut peer, response,
                                                    ),
                                                )
                                                .await;
                                            }
                                        });
                                    }
                                }
                            }
                            (LocalHookReport::Reconnect(_), None) => {
                                tokio::spawn(reconnect_reply(peer, ReconnectReply::Unsupported));
                            }
                            _ => {}
                        },
                    )
                    .await
                {
                    Ok(()) => fault.store(false, Ordering::Release),
                    Err(ReceiptHostError::Full | ReceiptHostError::Validation(_)) => {}
                    Err(_) => {
                        fault.store(true, Ordering::Release);
                        tokio::time::sleep(Duration::from_millis(100)).await;
                    }
                }
            }
        }))
    };
    let (stop_signal, stop) = watch::channel(false);
    let activation = Activation {
        plan: &plan,
        child_socket: &child_socket,
        receipts: &receipts,
        origin: &origin,
        intake_fault: &intake_fault,
        status: &status,
        stop,
    };
    let host = {
        let host = supervise_host(
            &mut requests,
            &mut continuation_uses,
            &mut target_lookups,
            &mut session_starts,
            &activation,
        );
        tokio::pin!(host);
        tokio::select! {
            biased;
            () = shutdown => {
                activation.mark_stopping();
                stop_signal.send_replace(true);
                host.await
            }
            result = &mut host => result,
        }
    };
    continuation_uses.close();
    while let Ok(request) = continuation_uses.try_recv() {
        match request {
            LocalSeatRequest::Continuation(evidence) => {
                report_discard(evidence.prompt_id(), "relay_stopped")
            }
            LocalSeatRequest::Reconnect(_, reply) => {
                let _ = reply.send(ReconnectReply::WorkerUnavailable);
            }
            LocalSeatRequest::Antigravity { .. } => {}
        }
    }
    receipt_task.abort();
    if let Some(task) = observation_task {
        task.abort();
    }
    control_task.abort();
    let _ = timeout(Duration::from_millis(250), receipt_task).await;
    let _ = control_task.await;
    host
}

async fn serve_control(
    installer: &Socket,
    installs: &mpsc::Sender<(Install, UnixStream)>,
    status: &Mutex<HostStatus>,
    intake_fault: &AtomicBool,
) {
    loop {
        let connection = tokio::select! {
            () = installs.closed() => break,
            connection = installer.accept() => connection,
        };
        let Ok(mut connection) = connection else {
            continue;
        };
        let Ok(Ok(request)) =
            timeout(Duration::from_secs(2), recv::<Install>(&mut connection)).await
        else {
            continue;
        };
        if request.version != HOST_VERSION || request.host_pid != std::process::id() {
            continue;
        }
        if request.inspect {
            let snapshot = status
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .snapshot(intake_fault);
            let _ = timeout(Duration::from_millis(250), send(&mut connection, &snapshot)).await;
        } else if let Err(mpsc::error::TrySendError::Full((_, mut connection))) =
            installs.try_send((request, connection))
        {
            // Keep one install waiting without making status wait behind it.
            let _ = timeout(
                Duration::from_millis(250),
                send(&mut connection, &InstallResult::Busy),
            )
            .await;
        }
    }
}

fn next_start_delay(delay: Duration) -> Duration {
    (delay * 2).min(START_RETRY_MAX)
}

/// Start the first child, retrying failures that can pass by themselves.
///
/// The service manager does not restart this host. A machine that has just
/// booted can take longer than one budget to run a new image. Every other
/// failure, such as a refused configuration or another build, ends the host with its reason.
async fn start_first_child(
    requests: &mut mpsc::Receiver<(Install, UnixStream)>,
    activation: &Activation<'_>,
) -> Result<Option<DeliveryChild>, Error> {
    let plan = activation.plan;
    let mut retry = ChildRetry::now();
    loop {
        // Read the selection again because an update can arrive between attempts.
        let attempt = async {
            let selected = fingerprint(&plan.executable)?;
            let image = tokio::select! {
                biased;
                () = stopping(&activation.stop) => return Ok(None),
                image = pin_image(plan, &selected, START_BUDGET) => image?,
            };
            // Once spawned, keep ownership of the child through the handshake,
            // even when a stop request races startup.
            spawn_child(plan, activation.child_socket, &selected, image, false)
                .await
                .map(Some)
        };
        let error = match attempt.await {
            Err(error) if error.first_start_can_recover() => error,
            outcome => return outcome,
        };
        retry = activation.postpone_start(retry, &error);
        let mut wait = std::pin::pin!(tokio::time::sleep_until(retry.at));
        loop {
            tokio::select! {
                biased;
                () = stopping(&activation.stop) => return Ok(None),
                () = &mut wait => break,
                Some((_, mut installer)) = requests.recv() => {
                    let reply = send(&mut installer, &InstallResult::ChildUnavailable);
                    let _ = timeout(Duration::from_millis(250), reply).await;
                }
            }
        }
    }
}

async fn supervise_host(
    requests: &mut mpsc::Receiver<(Install, UnixStream)>,
    continuation_uses: &mut mpsc::Receiver<LocalSeatRequest>,
    target_lookups: &mut mpsc::UnboundedReceiver<TargetLookup>,
    session_starts: &mut mpsc::Receiver<SessionStartHint>,
    activation: &Activation<'_>,
) -> Result<(), Error> {
    let Some(child) = start_first_child(requests, activation).await? else {
        return Ok(());
    };
    let mut child = Some(child);
    let outcome = serve_host(
        requests,
        continuation_uses,
        target_lookups,
        session_starts,
        &mut child,
        activation,
    )
    .await;
    activation.mark_stopping();
    if let Some(mut child) = child {
        child.stop(EXIT_BUDGET).await;
    }
    outcome
}

async fn serve_host(
    requests: &mut mpsc::Receiver<(Install, UnixStream)>,
    continuation_uses: &mut mpsc::Receiver<LocalSeatRequest>,
    target_lookups: &mut mpsc::UnboundedReceiver<TargetLookup>,
    session_starts: &mut mpsc::Receiver<SessionStartHint>,
    child: &mut Option<DeliveryChild>,
    activation: &Activation<'_>,
) -> Result<(), Error> {
    let mut recovery = None;
    let mut child_recovery_attempted = false;
    let mut pending_child_recovery = None;
    let mut pending_replacement: Option<ChildRetry> = None;
    let mut reconnect_attempt = 0_u64;
    if let Some(child) = child.as_ref() {
        activation
            .status
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .attach(child);
    }
    let mut tick = tokio::time::interval(Duration::from_millis(150));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        let can_start_child = child.is_none() && requests.is_empty();
        let recover_at = pending_child_recovery
            .as_ref()
            .filter(|_| can_start_child && recovery.is_none())
            .map(|pending: &PendingChildRecovery| pending.retry.at);
        let replace_at = pending_replacement
            .as_ref()
            .filter(|_| can_start_child && recovery.is_some())
            .map(|retry| retry.at);
        let receipt_deadline = child
            .as_ref()
            .and_then(|current| current.receipt.as_ref()?.deadline);
        let lookup_idle = child
            .as_ref()
            .is_none_or(|current| current.link.lookup.is_none());
        let ready_deferred = child
            .as_ref()
            .is_some_and(|current| current.deferred_ready.is_some());
        let (incoming, lookup_write) = child
            .as_mut()
            .map(|current| {
                let link = &mut current.link;
                (
                    Some((&mut current.deferred_ready, &mut link.incoming)),
                    link.writer.as_mut().zip(link.lookup.as_mut()),
                )
            })
            .unwrap_or_default();
        tokio::select! {
            biased;
            () = stopping(&activation.stop) => break,
            request = requests.recv(), if receipt_deadline.is_none() && !ready_deferred => {
                let Some((request, mut connection)) = request else { break; };
                child_recovery_attempted &= !child.as_ref().is_some_and(DeliveryChild::steady);
                let result = activate(request, &connection, child, &mut recovery, activation).await;
                activation.follow_up_replacement(child.as_ref(), recovery.as_ref(), &result, &mut pending_replacement);
                let result = match result {
                    Ok(result) => result,
                    Err(Error::Stopping) => break,
                    Err(Error::InstallerDisconnected) => continue,
                    Err(error) => {
                        emit(Priority::Important, format_args!("Managed Worker activation could not be verified: {error}"));
                        InstallResult::ChildUnavailable
                    }
                };
                if child.is_some() {
                    pending_child_recovery = None;
                }
                let _ = timeout(Duration::from_millis(250), send(&mut connection, &result)).await;
            }
            () = tokio::time::sleep_until(recover_at.unwrap_or_else(Instant::now)), if recover_at.is_some() => {
                let PendingChildRecovery { fingerprint, admission, retry } =
                    pending_child_recovery.take().ok_or(Error::Protocol)?;
                match recover_exited_child(&fingerprint, activation, requests).await {
                    Ok(Some(next)) => {
                        child_recovery_attempted = true;
                        activation.status.lock().unwrap_or_else(std::sync::PoisonError::into_inner).attach(child.insert(next));
                    }
                    Ok(None) => pending_child_recovery = Some(PendingChildRecovery { fingerprint, admission, retry }),
                    // Nothing was opened, so this does not use up the recovery.
                    Err(error) if error.start_can_recover() => {
                        pending_child_recovery = Some(PendingChildRecovery {
                            fingerprint,
                            admission,
                            retry: activation.postpone_start(retry, &error),
                        });
                    }
                    Err(error) => {
                        admission.record(AdmissionState::ChildRecoveryFailed);
                        emit(Priority::Important, format_args!(
                            "Managed Worker delivery child recovery failed: {error}. Run azami worker restart."
                        ));
                    }
                }
            }
            () = tokio::time::sleep_until(replace_at.unwrap_or_else(Instant::now)), if replace_at.is_some() => {
                let result = replace_child(child, &mut recovery, activation, None).await;
                if matches!(result, Err(Error::Stopping)) {
                    break;
                }
                activation.follow_up_replacement(child.as_ref(), recovery.as_ref(), &result, &mut pending_replacement);
                // The child's own messages finish its admission from here.
                if let (Some(_), Err(error)) = (child.as_ref(), &result) {
                    emit(Priority::Important, format_args!("Managed Worker activation could not be verified: {error}"));
                }
            }
            () = tokio::time::sleep_until(receipt_deadline.unwrap_or_else(Instant::now)), if receipt_deadline.is_some() => {
                child.as_mut().ok_or(Error::Protocol)?.expire_receipt(activation.receipts)?;
            }
            message = async {
                match incoming {
                    Some((deferred, incoming)) => match deferred.take() {
                        Some(ready) => Some(ready),
                        None => incoming.recv().await,
                    },
                    None => std::future::pending().await,
                }
            } => {
                if let Some(current) = child.as_mut() {
                    match message {
                        Some(message @ FromChild::Receipt { .. }) => {
                            if current.settle_receipt(activation.receipts, message).is_err() {
                                current.disconnect(activation.receipts);
                            }
                        }
                        Some(FromChild::Retired { transition, outcome, refusal }) => {
                            child_recovery_attempted &= !current.steady();
                            let result = finish_retirement(&transition, (outcome, refusal), child, &mut recovery, activation, None).await;
                            activation.follow_up_replacement(child.as_ref(), recovery.as_ref(), &result, &mut pending_replacement);
                            if let Err(error) = result {
                                emit(Priority::Important, format_args!("Managed Worker retirement could not be verified: {error}"));
                            }
                        }
                        Some(message @ FromChild::Ready { .. }) if current.committing.is_none() && current.link.writer.is_some() => {
                            if let Err(error) = current.begin_open(activation, message, recovery.is_some()).await {
                                emit(Priority::Important, format_args!("Managed Worker delivery admission could not open: {error}"));
                            }
                        }
                        Some(message @ (FromChild::Opened { .. } | FromChild::OpenInterrupted { .. })) => {
                            activation.observe_open(current, message, &mut recovery);
                        }
                        Some(_) => {}
                        None => {
                            current.disconnect(activation.receipts);
                            if let Some(exit) = current.process.try_wait()? && (current.committing.is_none() || current.retired) {
                                let mut previous = child.take().ok_or(Error::Protocol)?;
                                activation.status.lock().unwrap_or_else(std::sync::PoisonError::into_inner).delivery = None;
                                child_recovery_attempted &= !previous.steady();
                                #[cfg(test)]
                                if child_recovery_attempted {
                                    tests::pause_recovery_at(tests::RecoveryCheckpoint::SecondExitReaped).await;
                                }
                                if previous.retired {
                                    recovery = previous.committing.take();
                                    if exit.success() {
                                        pending_replacement = Some(ChildRetry::now());
                                    } else {
                                        activation.follow_up_replacement(None, recovery.as_ref(), &Err(Error::Refused), &mut pending_replacement);
                                    }
                                } else if child_recovery_attempted {
                                    previous.admission.record(AdmissionState::ChildRecoveryExhausted);
                                    emit(Priority::Important, format_args!(
                                        "Managed Worker delivery child exited ({exit}); automatic recovery was already attempted. Run azami worker restart."
                                    ));
                                } else {
                                    emit(Priority::Important, format_args!(
                                        "Managed Worker delivery child exited ({exit}); automatic recovery is pending."
                                    ));
                                    if recovery.is_some() {
                                        // The replacement exited before it opened. Start it once more.
                                        child_recovery_attempted = true;
                                        pending_replacement = Some(ChildRetry::now());
                                    } else {
                                        pending_child_recovery = Some(PendingChildRecovery {
                                            fingerprint: previous.fingerprint,
                                            admission: previous.admission,
                                            retry: ChildRetry::now(),
                                        });
                                    }
                                }
                            } else {
                                tokio::time::sleep(Duration::from_millis(50)).await;
                            }
                        }
                    }
                }
            }
            Some(request) = continuation_uses.recv() => {
                let generation = match &request {
                    LocalSeatRequest::Continuation(evidence) => &evidence.generation,
                    LocalSeatRequest::Reconnect(evidence, _) => &evidence.generation,
                    LocalSeatRequest::Antigravity { generation, .. } => generation,
                };
                let current = child.as_mut().filter(|current| {
                    current.owns_generation(generation)
                });
                match (request, current) {
                    (LocalSeatRequest::Continuation(evidence), Some(current)) =>
                    {
                        if current.link.send(&ToChild::Continuation(Box::new(evidence))).await.is_err() {
                            // The child exits when it sees the link close. Recovery starts from there.
                            current.link.writer = None;
                            current.disconnect(activation.receipts);
                        }
                    }
                    (LocalSeatRequest::Reconnect(evidence, reply), Some(current)) =>
                    {
                        reconnect_attempt = reconnect_attempt.checked_add(1).ok_or(Error::Protocol)?;
                        let attempt = reconnect_attempt;
                        let key = (evidence.generation.clone(), attempt);
                        {
                            let mut reconnects = current.reconnects.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                            reconnects.retain(|_, waiting| waiting.pending());
                            reconnects.insert(key.clone(), LocalReply::Reconnect(reply));
                        }
                        if current.link.send(&ToChild::Reconnect { attempt, evidence: Box::new(evidence) }).await.is_err() {
                            current.reconnects.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(&key);
                        }
                    }
                    (LocalSeatRequest::Reconnect(_, reply), None) => {
                        let _ = reply.send(ReconnectReply::WorkerUnavailable);
                    }
                    (LocalSeatRequest::Antigravity { generation, pid, expires, invocation, reply }, Some(current))
                        if !reply.is_closed() =>
                    {
                        reconnect_attempt = reconnect_attempt.checked_add(1).ok_or(Error::Protocol)?;
                        let attempt = reconnect_attempt;
                        let key = (generation.clone(), attempt);
                        {
                            let mut replies = current.reconnects.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                            replies.retain(|_, waiting| waiting.pending());
                            replies.insert(key.clone(), LocalReply::Antigravity(reply));
                        }
                        let frame = ToChild::AntigravityInvocation { generation, attempt, pid, expires, invocation };
                        if current.link.send(&frame).await.is_err() {
                            current.reconnects.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(&key);
                        }
                    }
                    (LocalSeatRequest::Antigravity { .. }, _) => {}
                    (LocalSeatRequest::Continuation(_), None) => {}
                }
            }
            _ = tick.tick() => {
                if let Some(current) = child.as_mut()
                    && current.start_receipt(activation).await.is_err()
                {
                    current.detach(activation.receipts);
                    current.admission.update(|previous| match previous {
                        AdmissionState::Open => AdmissionState::ChildDisconnected,
                        other => other,
                    });
                }
            }
            Some(SessionStartHint { generation, frame }) = session_starts.recv() => {
                if let Some(current) = child.as_mut().filter(|current| current.owns_generation(&generation))
                    && current.link.try_send_hint(&frame).is_err()
                {
                    current.disconnect(activation.receipts);
                }
            }
            keep_link = async {
                let Some((writer, (deadline, frame))) = lookup_write else {
                    return std::future::pending().await;
                };
                let outcome = tokio::time::timeout_at(*deadline, writer.write_all_buf(frame)).await;
                matches!(outcome, Ok(Ok(()))) || outcome.is_err() && frame.position() == 0
            } => {
                let current = child.as_mut().ok_or(Error::Protocol)?;
                current.link.lookup = None;
                if !keep_link {
                    current.link.writer = None;
                    current.link.reader.abort();
                }
            }
            Some(TargetLookup { generation, request, reply, queued_slot }) = target_lookups.recv(), if lookup_idle => {
                if !reply.is_closed()
                    && let Some(current) = child.as_mut().filter(|current| current.owns_generation(&generation))
                {
                    reconnect_attempt = reconnect_attempt.checked_add(1).ok_or(Error::Protocol)?;
                    let attempt = reconnect_attempt;
                    let key = (generation.clone(), attempt);
                    let Ok((size, bytes)) = encode_frame(&ToChild::ResolveTargets { attempt, generation, request }) else {
                        continue;
                    };
                    let frame = io::Cursor::new([size.as_slice(), bytes.as_slice()].concat());
                    current.link.lookup = Some((Instant::now() + target_resolution::BUDGET, frame));
                    let mut replies = current.reconnects.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    replies.retain(|_, waiting| waiting.pending());
                    replies.insert(key, LocalReply::Targets(reply));
                }
                drop(queued_slot);
            }
        }
    }
    Ok(())
}

pub(crate) struct AdapterSource {
    pub endpoint: Option<PathBuf>,
    pub observations: Option<watch::Receiver<Option<azami_plugin::worker::AdapterObservation>>>,
}

pub(crate) async fn run_child(
    token: String,
    receipt_data_directory: PathBuf,
    client: &Client,
    timing: WorkerTiming,
    (provider, adapter): (Arc<azami_worker::claude::ClaudeHost>, AdapterSource),
    (shutdown, observe): (
        impl Future<Output = ()>,
        impl Fn(azami_worker::WorkerLifecycle),
    ),
    deliver: impl AsyncFnMut(
        &azami_client::ConnectedWorker,
        &azami_worker::DeliveryInputGate,
        azami_client::Delivery,
    ) -> Result<(), ClientError>,
) -> Result<(), Error> {
    let version = child_version(std::env::var_os(CHILD_PROTOCOL).as_deref())?;
    let path = PathBuf::from(std::env::var_os(CHILD_SOCKET).ok_or(Error::Protocol)?);
    let mut stream = UnixStream::connect(&path).await?;
    if !same_user(&stream) {
        return Err(Error::Protocol);
    }
    let image = fingerprint(&std::env::current_exe()?)?;
    send(
        &mut stream,
        &Hello {
            version,
            token,
            fingerprint: image,
            build: format!("azami {}", azami_cli::build_identity::DISPLAY_VERSION),
        },
    )
    .await?;
    let link = Link::new(stream);
    let mut closed = link.closed.clone();
    let (ready, ready_receiver) = mpsc::channel(1);
    let (retire, retirements) = mpsc::channel(1);
    let (admission, progress) =
        if std::env::var_os(CHILD_ADMISSION_STATUS).as_deref() == Some("1".as_ref()) {
            let (admission, progress) = watch::channel(AdmissionProgress::Connecting);
            (Some(admission), Some(progress))
        } else {
            (None, None)
        };
    let (stop, stopped) = oneshot::channel::<()>();
    let connection = azami_worker::run_managed_connection(
        client,
        timing,
        Box::new(Arc::clone(&provider)),
        (
            async {
                tokio::select! {
                    () = shutdown => {},
                    _ = stopped => {},
                    _ = closed.wait_for(|closed| *closed) => {},
                }
            },
            observe,
        ),
        deliver,
        ManagedConnection {
            ready,
            retirements,
            admission,
            receipt_data_directory,
        },
    );
    let bridge = async {
        let _stop_on_exit = stop;
        child_bridge(
            link,
            ready_receiver,
            retire,
            client.origin().to_string(),
            progress,
            (
                std::env::var_os(CHILD_REPLACEMENT).as_deref() == Some("1".as_ref()),
                adapter,
            ),
            provider,
        )
        .await
    };
    let (connection, bridge) = tokio::join!(connection, bridge);
    bridge?;
    connection?;
    Ok(())
}

async fn child_bridge(
    mut link: Link<ToChild>,
    mut ready: mpsc::Receiver<GenerationReady>,
    retirements: mpsc::Sender<Retirement>,
    origin: String,
    mut progress: Option<watch::Receiver<AdmissionProgress>>,
    (replacing, source): (bool, AdapterSource),
    provider: Arc<azami_worker::claude::ClaudeHost>,
) -> Result<(), Error> {
    let AdapterSource {
        endpoint,
        mut observations,
    } = source;
    let adapter = AdapterReport { endpoint };
    let hints = azami_worker::continuation::SessionStartHints::default();
    let mut uses = tokio::task::JoinSet::new();
    let mut resolutions = tokio::task::JoinSet::new();
    let mut worker: Option<azami_client::ConnectedWorker> = None;
    let mut pending_commit = None;
    let mut pending_open = None;
    let mut receipt: Option<std::pin::Pin<Box<_>>> = None;
    if progress.is_some() {
        link.send(&FromChild::Admission {
            progress: AdmissionProgress::Connecting,
        })
        .await?;
    }
    loop {
        tokio::select! {
            biased;
            update = async {
                let Some(observations) = &mut observations else {
                    return std::future::pending().await;
                };
                observations.changed().await.ok()?;
                Some(observations.borrow_and_update().clone())
            } => match update {
                Some(observation) => link.send(&FromChild::AdapterObservation { observation }).await?,
                None => observations = None,
            },
            report = async {
                let Some(progress) = &mut progress else {
                    return std::future::pending().await;
                };
                progress.changed().await.ok()?;
                Some(*progress.borrow_and_update())
            } => match report {
                Some(progress) => link.send(&FromChild::Admission { progress }).await?,
                None => progress = None,
            },
            // Keep each Ready paired with its own response even if the next
            // connection finishes its setup before the previous Open arrives.
            next = ready.recv(), if receipt.is_none() && pending_open.is_none() => {
                let Some(GenerationReady { worker: connection, open, opened }) = next else { return Ok(()); };
                let generation = connection.generation().to_owned();
                // The host requires retirement evidence only when opening a replacement child.
                let retirement_ready = if replacing {
                    match connection.retire_delivery_generation(
                        "readiness", azami_client::WorkerRetirementAction::Check,
                    ).await {
                        Ok(()) => true,
                        Err(ClientError::WorkerRetirement(azami_client::WorkerRetirementRefusal::Unsupported)) => false,
                        Err(error) if azami_worker::transient_worker_connection_failure(error) => {
                            link.send(&FromChild::Admission { progress: AdmissionProgress::RetirementCheckWaiting }).await?;
                            // Releasing the unopened generation returns it to the Worker's existing reconnect loop.
                            continue;
                        }
                        Err(error) => return Err(Error::Transport(error)),
                    }
                } else {
                    false
                };
                let origin = azami_config::canonical_worker_origin(&origin).ok_or(Error::Protocol)?;
                link.send(&FromChild::Ready { origin, node: connection.node_id().into(), generation: generation.clone(), retirement_ready,
                    adapter: Some(adapter.clone()),
                }).await?;
                worker = None;
                pending_open = Some((connection, open, opened));
            }
            result = resolutions.join_next(), if !resolutions.is_empty() => {
                if let Some(Ok(reply)) = result {
                    link.send(&reply).await?;
                }
            }
            result = uses.join_next(), if !uses.is_empty() => {
                if let Some(Ok(Some((generation, attempt, reply)))) = result {
                    link.send(&FromChild::Reconnected { generation, attempt, reply }).await?;
                }
            },
            reply = async { receipt.as_mut().expect("active Receipt").await }, if receipt.is_some() => {
                receipt = None;
                link.send(&reply).await?;
            }
            command = link.incoming.recv() => match command {
                Some(ToChild::Receipt { attempt, generation, receipt: payload }) => {
                    let request = payload.into_request();
                    let command = request.command_id.clone();
                    if let Some(connection) = worker.as_ref().filter(|c| c.generation() == generation && receipt.is_none()) {
                        let connection = connection.clone();
                        receipt = Some(Box::pin(async move {
                            let owned = request.owned_evidence.as_option().is_some();
                            let result = connection.record_delivery_receipt(request).await.map(|_| ());
                            let settlement = if owned && result == Err(ClientError::ProtocolIncompatible) {
                                ReceiptSettlement::Retained
                            } else {
                                ReceiptSettlement::from_submission(result)
                            };
                            FromChild::Receipt { attempt, generation, command, settlement }
                        }));
                    } else {
                        link.send(&FromChild::Receipt { attempt, generation, command, settlement: ReceiptSettlement::Retained }).await?;
                    }
                }
                Some(ToChild::Continuation(evidence)) => {
                    if uses.len() < 8
                        && let Some(connection) = worker.as_ref().filter(|c| c.generation() == evidence.generation)
                    {
                        let connection = connection.clone();
                        let provider = Arc::clone(&provider);
                        uses.spawn(async move {
                            evidence.submit(&connection, provider.as_ref()).await;
                            None
                        });
                    }
                }
                Some(ToChild::SessionStart { target, session }) => {
                    if let Some(worker) = &worker {
                        let provider = Arc::clone(&provider);
                        hints.schedule(worker.generation().into(), target, session, move |target, session| async move {
                            provider.refresh_session_start(&target, &session).await;
                        });
                    }
                }
                Some(ToChild::LocalSessionStart(observation)) => {
                    if let Some(worker) = &worker {
                        hints.schedule_local(worker.generation().into(), Arc::clone(&provider), observation);
                    }
                }
                Some(ToChild::ResolveTargets { attempt, generation, request }) => {
                    let connected = worker.as_ref().is_some_and(|worker| worker.generation() == generation);
                    let provider = provider.clone();
                    let local = worker.is_none() && !request.sources.is_empty();
                    resolutions.spawn(async move {
                        let targets = if connected || local {
                            timeout(target_resolution::BUDGET, provider.resolve_adapter_targets(&request)).await.ok().and_then(Result::ok)
                        } else {
                            Some(Vec::new())
                        };
                        FromChild::ResolvedTargets { attempt, generation, targets }
                    });
                }
                Some(ToChild::Reconnect { attempt, evidence }) => {
                    let generation = evidence.generation.clone();
                    if uses.len() < 8
                        && let Some(connection) = worker.as_ref().filter(|c| c.generation() == generation)
                    {
                        let connection = connection.clone();
                        let provider = Arc::clone(&provider);
                        uses.spawn(async move {
                            let reply = evidence.submit(&connection, provider.as_ref()).await;
                            Some((generation, attempt, reply))
                        });
                    } else {
                        link.send(&FromChild::Reconnected {
                            generation, attempt, reply: ReconnectReply::WorkerUnavailable,
                        }).await?;
                    }
                }
                Some(ToChild::AntigravityInvocation { attempt, generation, pid, expires, invocation }) => {
                    if worker.as_ref().is_some_and(|current| current.generation() == generation)
                        && azami_worker::hook_receipts::antigravity_hook_deadline(expires).is_some()
                    {
                        resolutions.spawn(async move {
                            let response = azami_worker::antigravity::take_response(invocation, pid, expires).await;
                            FromChild::AntigravityResponse { attempt, generation, response }
                        });
                    } else {
                        link.send(&FromChild::AntigravityResponse { attempt, generation, response: None }).await?;
                    }
                }
                Some(ToChild::Prepare { transition, generation }) => {
                    if let Some(active) = receipt.take() { link.send(&active.await).await?; }
                    let (prepared, wait_prepared) = oneshot::channel();
                    let (commit, wait_commit) = oneshot::channel();
                    let (retired, wait_retired) = oneshot::channel();
                    let expires = Instant::now() + DRAIN_BUDGET;
                    let committed = Arc::new(AtomicBool::new(false));
                    let request = Retirement { transition: transition.clone(), generation, expires,
                        prepared, commit: wait_commit, committed: Arc::clone(&committed), retired };
                    // Dropping a previous sender aborts an uncommitted preparation.
                    drop(pending_commit.take());
                    let mut refusal = None;
                    let ok = if retirements.try_send(request).is_ok() {
                        match tokio::time::timeout_at(expires, wait_prepared).await {
                            Ok(Ok(Ok(()))) => true,
                            Ok(Ok(Err(error))) => {
                                if let ClientError::WorkerRetirement(reason) = error {
                                    refusal = Some(reason.into());
                                }
                                emit(Priority::Routine, format_args!("Managed Worker delivery pause did not complete: {error}"));
                                false
                            }
                            _ => false,
                        }
                    } else {
                        false
                    };
                    if ok {
                        pending_commit = Some((transition.clone(), commit, wait_retired, committed));
                    }
                    link.send(&FromChild::Prepared { transition, ok, refusal }).await?;
                }
                Some(ToChild::Commit { transition }) => {
                    if let Some(active) = receipt.take() { link.send(&active.await).await?; }
                    let mut refusal = None;
                    let outcome = if let Some((expected, commit, retired, committed)) = pending_commit.take()
                        && expected == transition
                    {
                        committed.store(true, Ordering::Release);
                        let _ = commit.send(());
                        match timeout(EXIT_BUDGET, retired).await {
                            Ok(Ok(Ok(()))) => RetirementOutcome::Retired,
                            Ok(Ok(Err(error))) => {
                                if let ClientError::WorkerRetirement(reason) = error {
                                    refusal = Some(reason.into());
                                }
                                emit(Priority::Routine, format_args!("Managed Worker released the delivery pause: {error}"));
                                RetirementOutcome::Released
                            }
                            _ => RetirementOutcome::Unknown,
                        }
                    } else {
                        RetirementOutcome::Unknown
                    };
                    let exited = matches!(outcome, RetirementOutcome::Retired);
                    link.send(&FromChild::Retired { transition, outcome, refusal }).await?;
                    if exited {
                        return Ok(());
                    }
                }
                Some(ToChild::Stop) | None => {
                    if let Some(active) = receipt.take() { link.send(&active.await).await?; }
                    return Ok(());
                }
                Some(ToChild::Open { generation }) => {
                    let Some((connection, open, opened)) = pending_open.take() else { return Err(Error::Protocol); };
                    if connection.generation() != generation {
                        return Err(Error::Protocol);
                    }
                    let confirmed = if open.send(()).is_ok() {
                        tokio::select! {
                            biased;
                            command = link.incoming.recv() => match command {
                                Some(ToChild::Stop) | None => return Ok(()),
                                Some(_) => return Err(Error::Protocol),
                            },
                            result = timeout(START_BUDGET, opened) => result.is_ok_and(|reply| reply.is_ok()),
                        }
                    } else {
                        false
                    };
                    if !confirmed {
                        link.send(&FromChild::OpenInterrupted { generation }).await?;
                        continue;
                    }
                    link.send(&FromChild::Opened { generation }).await?;
                    worker = Some(connection);
                }
                Some(ToChild::DeclineOpen { generation }) => {
                    if !pending_open.take().is_some_and(|(connection, _, _)| connection.generation() == generation) {
                        return Err(Error::Protocol);
                    }
                }

            }
        }
    }
}
