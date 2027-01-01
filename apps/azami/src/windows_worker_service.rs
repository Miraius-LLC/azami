//! The per-user Windows Task Scheduler Worker lifecycle.

mod control;
mod scheduler;

use std::{
    fs::File,
    io::{self, Write as _},
    path::{Path, PathBuf},
    process::ExitCode,
    time::Duration,
};

use azami_cli::{Failure, Language, ServiceFailure, SuccessReport, WorkerAction};
use azami_config::{CredentialError, WindowsWorkerServiceState};
use azami_plugin::windows_process::{Process, current_user_sid, image};
use serde::{Deserialize, Serialize};
use tokio::time::Instant;

pub(crate) use control::Managed;
use control::Runtime;
use scheduler::{Operation, State, TaskState};

const ENTRY: &str = "worker-login";
const OPERATION_BUDGET: Duration = Duration::from_secs(20);

type Result<T> = std::result::Result<T, ServiceFailure>;

#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
struct Registration {
    origin: String,
    executable: PathBuf,
    working_directory: PathBuf,
    deployment: Option<PathBuf>,
}

impl Registration {
    fn new(
        origin: &str,
        executable: Option<&Path>,
        working_directory: Option<&Path>,
        deployment: Option<&Path>,
    ) -> Result<Self> {
        let executable = executable.map_or_else(std::env::current_exe, std::path::absolute);
        let executable = executable.map_err(|_| ServiceFailure::ConfigurationInvalid)?;
        if !executable.is_file() {
            return Err(ServiceFailure::ExecutableUnavailable {
                path: executable.display().to_string(),
            });
        }
        let working_directory = match working_directory {
            Some(path) => std::path::absolute(path).ok(),
            None => std::env::var_os("USERPROFILE").map(PathBuf::from),
        }
        .filter(|path| path.is_absolute())
        .ok_or(ServiceFailure::ConfigurationInvalid)?;
        if !working_directory.is_dir() {
            return Err(ServiceFailure::ConfigurationInvalid);
        }
        let deployment = deployment
            .map(std::path::absolute)
            .transpose()
            .map_err(|_| ServiceFailure::ConfigurationInvalid)?;
        Ok(Self {
            origin: origin.into(),
            executable,
            working_directory,
            deployment,
        })
    }

    fn load(state: Option<&WindowsWorkerServiceState>) -> Result<Option<Self>> {
        state
            .map(WindowsWorkerServiceState::registration)
            .transpose()
            .map_err(state_failure)?
            .flatten()
            .map(|bytes| {
                serde_json::from_slice(&bytes).map_err(|_| ServiceFailure::DefinitionConflict)
            })
            .transpose()
    }

    fn start_image(&self) -> Result<(u64, u64)> {
        image(&self.executable).map_err(|_| ServiceFailure::ExecutableUnavailable {
            path: self.executable.display().to_string(),
        })
    }
}

fn state_failure(error: CredentialError) -> ServiceFailure {
    match error {
        CredentialError::MissingDirectory => ServiceFailure::ConfigurationInvalid,
        CredentialError::EnrollmentBusy => ServiceFailure::OperationFailed,
        _ => ServiceFailure::DefinitionConflict,
    }
}

fn instance_guard(state: &WindowsWorkerServiceState) -> Result<File> {
    state.lock_instance().map_err(|error| match error {
        CredentialError::EnrollmentBusy => ServiceFailure::StopTimeout,
        error => state_failure(error),
    })
}

pub(super) fn manual_instance() -> Result<File> {
    let state = WindowsWorkerServiceState::open(true)
        .map_err(state_failure)?
        .ok_or(ServiceFailure::ConfigurationInvalid)?;
    instance_guard(&state)
}

pub(super) struct PausedPluginWorker {
    _changes: File,
    instance: File,
    sid: String,
    restart: Option<Registration>,
}

impl PausedPluginWorker {
    pub(super) async fn restart(self) -> Result<()> {
        drop(self.instance);
        if let Some(registration) = self.restart {
            scheduler::request(
                Operation::Start,
                &self.sid,
                Some(&registration),
                Instant::now() + OPERATION_BUDGET,
            )
            .await?;
        }
        Ok(())
    }
}

pub(super) async fn stop_for_plugin_uninstall() -> Result<PausedPluginWorker> {
    let deadline = Instant::now() + OPERATION_BUDGET;
    let state = WindowsWorkerServiceState::open(true)
        .map_err(state_failure)?
        .ok_or(ServiceFailure::ConfigurationInvalid)?;
    let changes = state.lock_changes().map_err(state_failure)?;
    let sid = current_user_sid().map_err(|_| ServiceFailure::ManagerUnavailable)?;
    let restart = if let Some(registration) = Registration::load(Some(&state))? {
        let task =
            scheduler::request(Operation::Inspect, &sid, Some(&registration), deadline).await?;
        if task.registered && stop_verified(&registration, task.active, deadline).await? {
            Some(registration)
        } else {
            None
        }
    } else {
        None
    };
    Ok(PausedPluginWorker {
        _changes: changes,
        instance: instance_guard(&state)?,
        sid,
        restart,
    })
}

pub(crate) async fn run(
    deployment: Option<&Path>,
    action: &WorkerAction,
    json: bool,
    language: Language,
    install_origin: Option<&str>,
) -> std::result::Result<(), Failure> {
    let deadline = Instant::now() + OPERATION_BUDGET;
    let status = manage(deployment, action, install_origin, deadline)
        .await
        .map_err(Failure::Service)?;
    if json {
        azami_cli::write_json(io::stdout().lock(), &SuccessReport { result: status })
    } else {
        status.write(io::stdout().lock(), language)
    }
    .map_err(Failure::OutputFailed)
}

pub(crate) async fn remove_for_node() -> Result<()> {
    manage(
        None,
        &WorkerAction::Uninstall,
        None,
        Instant::now() + OPERATION_BUDGET,
    )
    .await?;
    Ok(())
}

pub(super) fn setup_name_deployment() -> Result<Option<Option<PathBuf>>> {
    let state = WindowsWorkerServiceState::open(false).map_err(state_failure)?;
    Ok(Registration::load(state.as_ref())?.map(|registration| registration.deployment))
}

async fn manage(
    deployment: Option<&Path>,
    action: &WorkerAction,
    install_origin: Option<&str>,
    deadline: Instant,
) -> Result<Status> {
    let sid = current_user_sid().map_err(|_| ServiceFailure::ManagerUnavailable)?;
    let install = matches!(action, WorkerAction::Install { .. });
    let state = WindowsWorkerServiceState::open(install).map_err(state_failure)?;
    let _lock = state
        .as_ref()
        .filter(|_| !matches!(action, WorkerAction::Status))
        .map(WindowsWorkerServiceState::lock_changes)
        .transpose()
        .map_err(state_failure)?;
    let registration = Registration::load(state.as_ref())?;
    let request = |operation| scheduler::request(operation, &sid, registration.as_ref(), deadline);
    let mut task = request(Operation::Inspect).await?;
    let mut runtime = None;
    match action {
        WorkerAction::Install {
            executable,
            working_directory,
        } => {
            let state = state.as_ref().ok_or(ServiceFailure::ConfigurationInvalid)?;
            let requested = Registration::new(
                install_origin.ok_or(ServiceFailure::ConfigurationInvalid)?,
                executable.as_deref(),
                working_directory.as_deref(),
                deployment,
            )?;
            if task.registered {
                if registration.as_ref() != Some(&requested) {
                    return Err(ServiceFailure::DefinitionConflict);
                }
            } else {
                let bytes = serde_json::to_vec(&requested)
                    .map_err(|_| ServiceFailure::ConfigurationInvalid)?;
                state.save_registration(&bytes).map_err(state_failure)?;
                scheduler::request(Operation::Register, &sid, Some(&requested), deadline).await?;
            }
            if !task.active {
                requested.start_image()?;
                // No earlier instance can be running outside the scheduler's view.
                drop(instance_guard(state)?);
                task =
                    scheduler::request(Operation::Start, &sid, Some(&requested), deadline).await?;
            }
            runtime = control::inspect(&requested, deadline).await?;
        }
        WorkerAction::Status => {
            if let Some(registration) = registration.as_ref().filter(|_| task.registered) {
                runtime = control::inspect(registration, deadline).await?;
            }
        }
        WorkerAction::Stop | WorkerAction::Restart | WorkerAction::Uninstall if task.registered => {
            let state = state.as_ref().ok_or(ServiceFailure::DefinitionConflict)?;
            let registration = registration
                .as_ref()
                .ok_or(ServiceFailure::DefinitionConflict)?;
            if matches!(action, WorkerAction::Restart) {
                registration.start_image()?;
            }
            stop_verified(registration, task.active, deadline).await?;
            let instance = instance_guard(state)?;
            task = if matches!(action, WorkerAction::Restart) {
                drop(instance);
                request(Operation::Start).await?
            } else if matches!(action, WorkerAction::Stop) {
                let stopped = request(Operation::Inspect).await?;
                drop(instance);
                stopped
            } else {
                // Hold the instance lock during removal so a logon trigger cannot
                // start a Worker between the exit check and deletion.
                let removed = request(Operation::Remove).await?;
                state.clear_registration().map_err(state_failure)?;
                drop(instance);
                removed
            };
        }
        WorkerAction::Restart => return Err(ServiceFailure::StartFailed),
        WorkerAction::Stop | WorkerAction::Uninstall => {}
        _ => return Err(ServiceFailure::ConfigurationInvalid),
    }
    if task.priority_refused
        && let Some(mut log) = state.as_ref().and_then(|state| state.open_log().ok())
    {
        let _ = writeln!(
            log,
            "Task Scheduler refused the normal priority. The Worker started at its earlier priority."
        );
    }
    Ok(Status {
        scheduler: task,
        runtime,
        log: state.as_ref().map(WindowsWorkerServiceState::log_path),
    })
}

async fn stop_verified(
    registration: &Registration,
    active: bool,
    deadline: Instant,
) -> Result<bool> {
    if let Some(process) = control::stop(registration, deadline).await? {
        wait_for_exit(process, deadline).await?;
        Ok(true)
    } else if active {
        // The task may be starting in another logon.
        Err(ServiceFailure::StopTimeout)
    } else {
        Ok(false)
    }
}

async fn wait_for_exit(process: Process, deadline: Instant) -> Result<()> {
    let milliseconds = u32::try_from(
        deadline
            .saturating_duration_since(Instant::now())
            .as_millis(),
    )
    .unwrap_or(u32::MAX - 1);
    let exit = tokio::task::spawn_blocking(move || process.wait_for_exit(milliseconds));
    if matches!(
        tokio::time::timeout_at(deadline, exit).await,
        Ok(Ok(Ok(true)))
    ) {
        Ok(())
    } else {
        Err(ServiceFailure::StopTimeout)
    }
}

#[derive(Serialize)]
struct Status {
    scheduler: State,
    runtime: Option<Runtime>,
    log: Option<PathBuf>,
}

impl Status {
    fn write(self, mut output: impl io::Write, language: Language) -> io::Result<()> {
        let japanese = language == Language::Japanese;
        let (en, ja) = match self.scheduler.task_state {
            Some(TaskState::Running) => ("Running", "実行中"),
            Some(TaskState::Queued) => ("Queued", "開始待ち"),
            Some(TaskState::Ready) => ("Ready", "起動可能"),
            Some(TaskState::Disabled) => ("Disabled", "無効"),
            None if !self.scheduler.registered => ("Not registered", "未登録"),
            Some(TaskState::Unknown) | None => ("Unknown", "不明"),
        };
        if japanese {
            writeln!(output, "タスク スケジューラのログオンタスク: {ja}")?;
        } else {
            writeln!(output, "Task Scheduler login task: {en}")?;
        }
        if let Some(runtime) = self.runtime {
            if japanese {
                let connection = match runtime.connection {
                    control::Connection::Starting => "接続待ち",
                    control::Connection::Connected => "接続済み",
                    control::Connection::Disconnected => "切断",
                    control::Connection::Stopping => "停止中",
                    control::Connection::Failed => "失敗",
                };
                writeln!(
                    output,
                    "Worker PID {} / Server 接続: {connection}",
                    runtime.pid
                )?;
            } else {
                writeln!(
                    output,
                    "Worker PID {} / connection {:?}",
                    runtime.pid, runtime.connection
                )?;
            }
            writeln!(output, "azami {} ({})", runtime.version, runtime.commit)?;
            match (japanese, runtime.adapter) {
                (true, Some(control::Adapter::Active { endpoint })) => {
                    writeln!(output, "連携先: {}", endpoint.display())?;
                }
                (false, Some(control::Adapter::Active { endpoint })) => {
                    writeln!(output, "Adapter endpoint: {}", endpoint.display())?;
                }
                (true, Some(control::Adapter::Inactive)) => writeln!(output, "連携先: 無効")?,
                (false, Some(control::Adapter::Inactive)) => writeln!(output, "Adapter: Inactive")?,
                (_, None) => {}
            }
        } else if self.scheduler.active {
            if japanese {
                writeln!(
                    output,
                    "このログオンからは Worker の PID と Server 接続を確認できません。Windows の対話ログオンで azami node show を実行してください。"
                )?;
            } else {
                writeln!(
                    output,
                    "The Worker PID and Server connection cannot be verified from this logon. Run azami node show from the interactive Windows session."
                )?;
            }
        }
        if let Some(result) = self.scheduler.last_result {
            // SCHED_S_TASK_RUNNING is a Task Scheduler status, not a Worker exit.
            if result == 0x0004_1301 {
                if japanese {
                    writeln!(
                        output,
                        "タスク スケジューラの結果: タスクは実行中 (0x00041301)"
                    )?;
                } else {
                    writeln!(
                        output,
                        "Task Scheduler result: Task is running (0x00041301)"
                    )?;
                }
            } else if japanese {
                writeln!(output, "タスク スケジューラの結果: {result}")?;
            } else {
                writeln!(output, "Task Scheduler result: {result}")?;
            }
        }
        if let Some(path) = self.log {
            writeln!(output, "{}", path.display())?;
        }
        Ok(())
    }
}

/// Private entry point used by the verified login task.
pub(crate) fn invocation() -> Option<ExitCode> {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(std::ffi::OsStr::new(ENTRY)) || args.next().is_some() {
        return None;
    }
    Some(ExitCode::from(managed_start()))
}

fn managed_start() -> u8 {
    let launch = || -> Result<_> {
        let state = WindowsWorkerServiceState::open(false)
            .map_err(state_failure)?
            .ok_or(ServiceFailure::ConfigurationInvalid)?;
        let instance = instance_guard(&state)?;
        let registration =
            Registration::load(Some(&state))?.ok_or(ServiceFailure::ConfigurationInvalid)?;
        let current = std::env::current_exe().map_err(|_| ServiceFailure::ConfigurationInvalid)?;
        if image(&current).ok() != Some(registration.start_image()?) {
            return Err(ServiceFailure::DefinitionConflict);
        }
        let log = state.open_log().map_err(state_failure)?;
        Ok((registration, instance, log))
    };
    let (registration, _instance, mut log) = match launch() {
        Ok(launch) => launch,
        Err(error) => {
            return Failure::Service(error)
                .terminal_report(Language::English)
                .exit_code;
        }
    };
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(_) => {
            return Failure::Service(ServiceFailure::StartFailed)
                .terminal_report(Language::English)
                .exit_code;
        }
    };
    runtime.block_on(async {
        let managed = match Managed::start() {
            Ok(managed) => managed,
            Err(error) => {
                let failure = Failure::Service(error);
                let report = failure.terminal_report(Language::English);
                let _ = writeln!(log, "{report}");
                return report.exit_code;
            }
        };
        let _ = writeln!(
            log,
            "Starting Windows login Worker, PID {}, azami {} ({})",
            std::process::id(),
            azami_cli::build_identity::VERSION,
            azami_cli::build_identity::COMMIT
        );
        let mut output = crate::worker_output::WorkerOutput::default();
        output.service_log = log.try_clone().ok();
        let result = crate::run_worker(
            registration.deployment.as_deref(),
            WorkerAction::Start,
            false,
            Language::English,
            &mut output,
            Some((&managed, &registration.origin)),
        )
        .await;
        if output.deadline.is_some() {
            return output.finish(result, false, Language::English);
        }
        match result {
            Ok(()) => 0,
            Err(error) => {
                let report = error.terminal_report(Language::English);
                let _ = writeln!(log, "{report}");
                report.exit_code
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worker_connection_status_is_localized_and_json_values_stay_stable() {
        for (value, english, japanese) in [
            ("starting", "Starting", "接続待ち"),
            ("connected", "Connected", "接続済み"),
            ("disconnected", "Disconnected", "切断"),
            ("stopping", "Stopping", "停止中"),
            ("failed", "Failed", "失敗"),
        ] {
            for (language, expected) in [
                (
                    Language::English,
                    format!("Worker PID 42 / connection {english}"),
                ),
                (
                    Language::Japanese,
                    format!("Worker PID 42 / Server 接続: {japanese}"),
                ),
            ] {
                let status = Status {
                    scheduler: serde_json::from_value(serde_json::json!({
                        "registered": true, "active": true, "task_state": "running"
                    }))
                    .unwrap(),
                    runtime: Some(
                        serde_json::from_value(serde_json::json!({
                            "pid": 42, "birth": 100, "version": "v", "commit": "c",
                            "connection": value, "adapter": null
                        }))
                        .unwrap(),
                    ),
                    log: None,
                };
                assert_eq!(
                    serde_json::to_value(&status).unwrap()["runtime"]["connection"],
                    value
                );
                let mut output = Vec::new();
                status.write(&mut output, language).unwrap();
                let output = String::from_utf8(output).unwrap();
                assert!(output.lines().any(|line| line == expected), "{output}");
            }
        }
    }

    #[test]
    fn running_login_task_reports_unverified_worker_from_another_logon() {
        let scheduler =
            r#"{"registered":true,"active":true,"task_state":"running","last_result":267009}"#;
        for (language, running, unverified) in [
            (
                Language::English,
                "Task Scheduler login task: Running",
                "cannot be verified from this logon",
            ),
            (
                Language::Japanese,
                "タスク スケジューラのログオンタスク: 実行中",
                "このログオンからは Worker の PID と Server 接続を確認できません",
            ),
        ] {
            let status = Status {
                scheduler: serde_json::from_str(scheduler).unwrap(),
                runtime: None,
                log: None,
            };
            let report = serde_json::to_value(&status).unwrap();
            assert_eq!(report["scheduler"]["active"], true);
            assert_eq!(report["scheduler"]["last_result"], 267009);
            assert!(report["runtime"].is_null());

            let mut output = Vec::new();
            status.write(&mut output, language).unwrap();
            let output = String::from_utf8(output).unwrap();
            assert!(output.contains(running), "{output}");
            assert!(output.contains(unverified), "{output}");
            assert!(output.contains("0x00041301"), "{output}");
            assert!(!output.contains("None"), "{output}");
        }
    }

    #[test]
    fn registration_uses_the_windows_profile_as_its_default_directory() {
        let profile = PathBuf::from(std::env::var_os("USERPROFILE").unwrap());
        let default = Registration::new("https://example.test", None, None, None).unwrap();
        let explicit =
            Registration::new("https://example.test", None, Some(&profile), None).unwrap();
        assert_eq!(default, explicit);
    }
}
