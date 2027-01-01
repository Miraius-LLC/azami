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
    /// Task Scheduler kept the earlier priority, and the task started with it.
    #[serde(default, skip_serializing)]
    pub(super) priority_refused: bool,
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

#[cfg(test)]
mod tests {
    use super::*;

    const SID: &str = "S-1-5-21-1";

    /// The existing task, as the stand-in for Task Scheduler should hold it.
    #[derive(Clone, Copy, Serialize)]
    struct Installed {
        sid: &'static str,
        priority: Option<u8>,
        active: bool,
        refuse_registration: bool,
        executable: &'static str,
        working_directory: &'static str,
    }

    const EARLIER_BUILD: Installed = Installed {
        sid: SID,
        priority: Some(7),
        active: false,
        refuse_registration: false,
        executable: r"C:\azami.exe",
        working_directory: r"C:\home",
    };

    /// Runs the shipped script and returns its calls to the stand-in and its answer.
    async fn run(operation: Operation, installed: Installed) -> (Vec<String>, serde_json::Value) {
        let registration = Registration {
            origin: "https://example.test".into(),
            executable: r"C:\azami.exe".into(),
            working_directory: r"C:\home".into(),
            deployment: None,
        };
        let input = serde_json::to_vec(&Request {
            operation,
            sid: SID,
            registration: Some(&registration),
        })
        .unwrap();
        let system = PathBuf::from(winsafe::GetSystemDirectory().unwrap());
        let mut child = Command::new(system.join(r"WindowsPowerShell\v1.0\powershell.exe"))
            .args(["-NoProfile", "-NonInteractive", "-Command"])
            .arg(concat!(
                include_str!("scheduler_fixture.ps1"),
                include_str!("scheduler.ps1")
            ))
            .env(
                "AZAMI_TEST_SCHEDULER",
                serde_json::to_string(&installed).unwrap(),
            )
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(&input).await.unwrap();
        drop(stdin);
        let output = timeout_at(
            Instant::now() + std::time::Duration::from_secs(30),
            child.wait_with_output(),
        )
        .await
        .unwrap()
        .unwrap();
        let calls = String::from_utf8_lossy(&output.stderr)
            .lines()
            .filter(|line| line.starts_with("register ") || line.starts_with("run "))
            .map(str::to_owned)
            .collect();
        assert!(output.status.success(), "{output:?}");
        (calls, serde_json::from_slice(&output.stdout).unwrap())
    }

    #[tokio::test]
    async fn a_new_task_runs_at_normal_priority() {
        let (calls, answer) = run(
            Operation::Register,
            Installed {
                priority: None,
                ..EARLIER_BUILD
            },
        )
        .await;
        assert_eq!(calls, ["register flags=2 priority=4"]);
        assert_eq!(answer["registered"], true);
    }

    #[tokio::test]
    async fn a_task_from_an_earlier_build_is_accepted_and_updated_at_its_next_start() {
        for active in [false, true] {
            let installed = Installed {
                active,
                ..EARLIER_BUILD
            };
            let (calls, answer) = run(Operation::Inspect, installed).await;
            assert!(calls.is_empty(), "{calls:?}");
            assert_eq!(answer["registered"], true);
            assert_eq!(answer["active"], active);
        }
        let (calls, answer) = run(Operation::Start, EARLIER_BUILD).await;
        assert_eq!(calls, ["register flags=4 priority=4", "run priority=4"]);
        assert_eq!(answer["active"], true);
    }

    #[tokio::test]
    async fn an_updated_task_starts_without_another_update() {
        // Also the state left when an update finished and its start did not.
        let (calls, answer) = run(
            Operation::Start,
            Installed {
                priority: Some(4),
                ..EARLIER_BUILD
            },
        )
        .await;
        assert_eq!(calls, ["run priority=4"]);
        assert_eq!(answer["active"], true);
    }

    #[tokio::test]
    async fn a_refused_update_starts_the_task_at_its_earlier_priority() {
        let (calls, answer) = run(
            Operation::Start,
            Installed {
                refuse_registration: true,
                ..EARLIER_BUILD
            },
        )
        .await;
        assert_eq!(calls, ["register flags=4 priority=4", "run priority=7"]);
        assert_eq!(answer["active"], true);
        assert_eq!(answer["priority_refused"], true);
    }

    #[tokio::test]
    async fn a_running_or_foreign_task_is_left_unchanged() {
        for (installed, failure) in [
            (
                Installed {
                    active: true,
                    ..EARLIER_BUILD
                },
                "start_failed",
            ),
            (
                Installed {
                    executable: r"C:\other.exe",
                    ..EARLIER_BUILD
                },
                "definition_conflict",
            ),
        ] {
            let (calls, answer) = run(Operation::Start, installed).await;
            assert!(calls.is_empty(), "{calls:?}");
            assert_eq!(answer["failure"], failure);
        }
    }
}
