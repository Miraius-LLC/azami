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
    if azami_config::TEST_FIXTURES_ENABLED
        && let Some(root) = std::env::var_os("AZAMI_TEST_SERVICE_HOME").map(PathBuf::from)
    {
        return fixture_request(operation, &root);
    }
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

fn fixture_request(operation: Operation, root: &std::path::Path) -> Result<State, ServiceFailure> {
    if std::env::var_os("LOCALAPPDATA").as_deref() != Some(root.as_os_str())
        || !root.join(".azami-service-fixture").is_file()
    {
        return Err(ServiceFailure::ConfigurationInvalid);
    }
    let state = root.join("scheduler-fixture-task");
    match operation {
        Operation::Inspect => {}
        Operation::Register | Operation::Start => {
            std::fs::write(&state, "azami-worker-fixture")
                .map_err(|_| ServiceFailure::OperationFailed)?;
            if matches!(operation, Operation::Start) {
                use std::io::Write as _;
                let mut starts = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(root.join("scheduler-fixture-starts"))
                    .map_err(|_| ServiceFailure::OperationFailed)?;
                writeln!(starts, "start").map_err(|_| ServiceFailure::OperationFailed)?;
            }
        }
        Operation::Remove if state.exists() => {
            std::fs::remove_file(&state).map_err(|_| ServiceFailure::OperationFailed)?;
        }
        Operation::Remove => {}
    }
    Ok(State {
        task_state: state.is_file().then_some(TaskState::Ready),
        registered: state.is_file(),
        ..State::default()
    })
}
