//! Read-only status for a previously installed parent/child Worker.

use std::{io, path::Path, time::Duration};

use serde::{Deserialize, Serialize};
use tokio::{
    io::{AsyncReadExt as _, AsyncWriteExt as _},
    net::UnixStream,
    time::timeout,
};

const FRAME_LIMIT: usize = 32 * 1024;

#[derive(Serialize, Deserialize)]
pub(crate) struct Status {
    pub delivery_pid: Option<u32>,
    pub running_fingerprint: Option<String>,
    pub delivery_ready: bool,
    pub recovery_pending: bool,
    pub receipt_intake_fault: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub admission: Option<Admission>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum AdmissionState {
    AwaitingChild,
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
    ActivationPending,
    Stopping,
}

impl AdmissionState {
    pub(crate) fn message(self) -> &'static str {
        match self {
            Self::AwaitingChild => "admission-awaiting-child",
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

pub(crate) async fn status(receipt: &Path, host_pid: u32) -> Option<Status> {
    timeout(Duration::from_millis(500), async {
        let mut stream = UnixStream::connect(receipt.with_file_name("install.sock"))
            .await
            .ok()?;
        if stream.peer_cred().ok()?.uid() != nix::unistd::Uid::effective().as_raw() {
            return None;
        }
        // This is the legacy host's read-only command. The target is unused
        // for inspection, and the host checks the PID of its own service.
        let request = serde_json::to_vec(&serde_json::json!({
            "version": 1,
            "host_pid": host_pid,
            "target": "",
            "inspect": true,
        }))
        .ok()?;
        stream
            .write_u32(u32::try_from(request.len()).ok()?)
            .await
            .ok()?;
        stream.write_all(&request).await.ok()?;
        read_status(&mut stream).await.ok()
    })
    .await
    .ok()
    .flatten()
}

async fn read_status(stream: &mut UnixStream) -> io::Result<Status> {
    let size = stream.read_u32().await? as usize;
    if size == 0 || size > FRAME_LIMIT {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut bytes = vec![0; size];
    stream.read_exact(&mut bytes).await?;
    serde_json::from_slice(&bytes).map_err(io::Error::other)
}
