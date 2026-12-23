use std::{path::PathBuf, process::Stdio};

use azami_cli::ServiceFailure;
use serde::{Deserialize, Serialize};
use tokio::{
    io::AsyncWriteExt as _,
    process::Command,
    time::{Instant, timeout_at},
};

use super::Registration;

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Operation {
    Inspect,
    Register,
    Start,
    Remove,
}

#[derive(Serialize)]
struct Request<'a> {
    operation: Operation,
    sid: &'a str,
    registration: Option<&'a Registration>,
}

#[derive(Default, Deserialize, Serialize)]
pub(super) struct State {
    #[serde(skip_serializing)]
    pub(super) task_state: Option<TaskState>,
    pub(super) registered: bool,
    pub(super) active: bool,
    pub(super) last_result: Option<i64>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum TaskState {
    Unknown,
    Disabled,
    Queued,
    Ready,
    Running,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Response {
    State(State),
    Failure { failure: SchedulerFailure },
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum SchedulerFailure {
    DefinitionConflict,
    StartFailed,
    StopUnverified,
}

pub(super) async fn request(
    operation: Operation,
    sid: &str,
    registration: Option<&Registration>,
    deadline: Instant,
) -> Result<State, ServiceFailure> {
    let system = winsafe::GetSystemDirectory().map_err(|_| ServiceFailure::ManagerUnavailable)?;
    let executable = PathBuf::from(system).join(r"WindowsPowerShell\v1.0\powershell.exe");
    let input = serde_json::to_vec(&Request {
        operation,
        sid,
        registration,
    })
    .map_err(|_| ServiceFailure::ConfigurationInvalid)?;
    let response = timeout_at(deadline, async {
        let mut child = Command::new(executable)
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                include_str!("scheduler.ps1"),
            ])
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()?;
        let mut stdin = child.stdin.take().expect("piped Scheduler input");
        stdin.write_all(&input).await?;
        drop(stdin);
        child.wait_with_output().await
    })
    .await
    .map_err(|_| ServiceFailure::ManagerUnavailable)?
    .map_err(|_| ServiceFailure::ManagerUnavailable)?;
    if !response.status.success() {
        return Err(ServiceFailure::ManagerUnavailable);
    }
    match serde_json::from_slice(&response.stdout)
        .map_err(|_| ServiceFailure::ManagerUnavailable)?
    {
        Response::State(state) => Ok(state),
        Response::Failure { failure } => Err(match failure {
            SchedulerFailure::DefinitionConflict => ServiceFailure::DefinitionConflict,
            SchedulerFailure::StartFailed => ServiceFailure::StartFailed,
            SchedulerFailure::StopUnverified => ServiceFailure::StopTimeout,
        }),
    }
}
