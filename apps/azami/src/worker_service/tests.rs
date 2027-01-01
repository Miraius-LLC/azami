use super::*;

use std::cell::{Cell, RefCell};

#[derive(Default)]
struct FakeManager {
    job: RefCell<Option<Job>>,
    actions: RefCell<Vec<Vec<String>>>,
    fail: Cell<bool>,
    stubborn: Cell<bool>,
    unknown_after_kill: Cell<bool>,
    replace_on_bootout: RefCell<Option<(PathBuf, Vec<u8>)>>,
    inspections: Cell<usize>,
    #[cfg(target_os = "linux")]
    unavailable: Cell<bool>,
    replace_on_inspection: RefCell<Option<(usize, Job)>>,
}

impl Manager for FakeManager {
    fn inspect(&self, _: &Paths) -> Result<Option<Job>, Error> {
        #[cfg(target_os = "linux")]
        if self.unavailable.get() {
            return Err(Error::ManagerUnavailable);
        }
        let count = self.inspections.get() + 1;
        self.inspections.set(count);
        let mut replacement = self.replace_on_inspection.borrow_mut();
        if replacement.as_ref().is_some_and(|(at, _)| *at == count) {
            *self.job.borrow_mut() = replacement.take().map(|(_, job)| job);
        }
        Ok(self.job.borrow().clone())
    }
    fn action(&self, args: &[String]) -> Result<(), Error> {
        self.actions.borrow_mut().push(args.to_vec());
        if self.fail.get() {
            return Err(Error::OperationFailed);
        }
        match args[0].as_str() {
            "kill" if !self.stubborn.get() => {
                if let Some(job) = self.job.borrow_mut().as_mut() {
                    job.pid = None;
                    job.state = if self.unknown_after_kill.get() {
                        "unknown"
                    } else {
                        "stopped"
                    }
                    .into();
                }
            }
            "bootout" => {
                *self.job.borrow_mut() = None;
                if let Some((path, bytes)) = self.replace_on_bootout.borrow_mut().take() {
                    fs::write(path, bytes).unwrap();
                }
            }
            _ => {}
        }
        Ok(())
    }
}

pub(super) fn fixture() -> (tempfile::TempDir, Paths, Plan) {
    let temp = tempfile::Builder::new()
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir_in("/tmp")
        .unwrap();
    let home = temp.path().canonicalize().unwrap();
    let paths = Paths::new(
        home.clone(),
        nix::unistd::Uid::effective().as_raw(),
        "org.azami.test.worker-autostart".into(),
    );
    let plan = Plan {
        executable: home.join("bin/azami & development"),
        config: None,
        working_directory: home.clone(),
        provider_socket: Some(home.join("herdr.sock")),
        provider_source: "default".into(),
        interactive: false,
        environment: BTreeMap::from([
            ("HOME".into(), string(&home).unwrap()),
            (
                "XDG_RUNTIME_DIR".into(),
                string(&home.join("runtime")).unwrap(),
            ),
            (
                WORKER_PROVIDER_SOCKET_ENV.into(),
                string(&home.join("herdr.sock")).unwrap(),
            ),
        ]),
    };
    (temp, paths, plan)
}

fn register(paths: &Paths, plan: &Plan, manager: &FakeManager) {
    *manager.job.borrow_mut() = Some(Job {
        path: paths.plist.clone(),
        arguments: arguments(paths, plan).unwrap(),
        pid: Some(12345),
        state: "running".into(),
    });
}

#[test]
fn operation_lock_releases_while_a_duplicate_descriptor_is_open() {
    let (_temp, paths, _) = fixture();
    let lock_guard = lock(&paths).unwrap();
    let duplicate = lock_guard.duplicate_descriptor().unwrap();
    assert!(matches!(lock(&paths), Err(Error::OperationFailed)));

    drop(lock_guard);
    let next_guard = lock(&paths).expect("released lock despite the open duplicate");
    assert!(matches!(lock(&paths), Err(Error::OperationFailed)));
    drop(duplicate);
    drop(next_guard);
}

#[test]
fn private_definition_escapes_paths_and_clears_inherited_environment() {
    let (_temp, paths, plan) = fixture();
    let _lock = lock(&paths).unwrap();
    prepare_files(&paths, &plan).unwrap();
    let bytes = fs::read(&paths.plist).unwrap();
    let text = String::from_utf8(bytes).unwrap();
    assert!(text.contains("azami &amp; development"));
    assert!(text.contains("<string>/usr/bin/env</string><string>-i</string>"));
    assert!(text.contains("<key>KeepAlive</key><false/>"));
    for path in [
        paths.plist.clone(),
        paths.manifest(),
        paths.log("stdout"),
        paths.log("stderr"),
    ] {
        assert_eq!(
            fs::metadata(path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    assert_eq!(
        fs::metadata(&paths.state).unwrap().permissions().mode() & 0o777,
        0o700
    );
    assert!(owned(&paths, &FakeManager::default()).unwrap().0.is_some());
    assert!(lock(&paths).is_err());
}

#[test]
fn foreign_edited_and_symlinked_definitions_are_not_adopted() {
    let (_temp, paths, plan) = fixture();
    let _lock = lock(&paths).unwrap();
    prepare_files(&paths, &plan).unwrap();
    fs::write(&paths.plist, b"foreign").unwrap();
    assert!(matches!(
        owned(&paths, &FakeManager::default()),
        Err(Error::DefinitionConflict)
    ));
    fs::remove_file(&paths.plist).unwrap();
    std::os::unix::fs::symlink(paths.manifest(), &paths.plist).unwrap();
    assert!(matches!(
        owned(&paths, &FakeManager::default()),
        Err(Error::DefinitionConflict)
    ));
    fs::remove_file(&paths.plist).unwrap();
    atomic_write(&paths.plist, &plist(&paths, &plan).unwrap()).unwrap();
    fs::remove_file(paths.manifest()).unwrap();
    assert!(matches!(
        owned(&paths, &FakeManager::default()),
        Err(Error::DefinitionConflict)
    ));
}

#[tokio::test]
async fn install_and_status_explain_a_writable_home_before_registering() {
    let (_temporary, paths, _) = fixture();
    fs::set_permissions(&paths.home, fs::Permissions::from_mode(0o770)).unwrap();
    let manager = FakeManager::default();
    for action in [
        WorkerAction::Install {
            executable: None,
            working_directory: None,
        },
        WorkerAction::Status,
    ] {
        let Err(error) = apply_action(&paths, &manager, None, &action, None, None).await else {
            panic!("the service must reject a writable HOME");
        };
        for (language, reason) in [
            (Language::English, "Other users can write"),
            (Language::Japanese, "他のユーザー"),
        ] {
            let report = error.terminal_report(language);
            assert_eq!(report.code, "service_directory_writable");
            assert_eq!(report.exit_code, 5);
            assert!(!report.retry_safe);
            assert_eq!(report.next_commands, ["azami node show"]);
            assert!(report.message.contains(reason), "{}", report.message);
            assert!(report.message.contains(&*paths.home.to_string_lossy()));
            assert!(report.message.contains("chmod go-w"));
            assert!(!report.message.contains("0755"));
        }
    }
    assert!(!paths.state.exists());
    assert!(!paths.plist.exists());
    assert!(manager.actions.borrow().is_empty());
    assert_eq!(fs::metadata(&paths.home).unwrap().mode() & 0o777, 0o770);
}

#[test]
fn partial_state_is_owned_only_with_matching_manager_arguments() {
    let (_temp, paths, plan) = fixture();
    let _lock = lock(&paths).unwrap();
    prepare_files(&paths, &plan).unwrap();
    let manager = FakeManager::default();
    register(&paths, &plan, &manager);
    fs::remove_file(&paths.plist).unwrap();
    assert!(owned(&paths, &manager).is_ok());
    manager
        .job
        .borrow_mut()
        .as_mut()
        .unwrap()
        .arguments
        .push("foreign".into());
    assert!(matches!(
        owned(&paths, &manager),
        Err(Error::DefinitionConflict)
    ));
    assert!(manager.actions.borrow().is_empty());
}

#[tokio::test]
async fn graceful_stop_and_timeout_never_force_or_replace() {
    let (_temp, paths, plan) = fixture();
    let _lock = lock(&paths).unwrap();
    prepare_files(&paths, &plan).unwrap();
    let manager = FakeManager::default();
    register(&paths, &plan, &manager);
    manager.stubborn.set(true);
    assert!(matches!(
        stop(&paths, &manager, Duration::ZERO).await,
        Err(Error::StopTimeout)
    ));
    assert_eq!(manager.actions.borrow().len(), 1);
    assert_eq!(manager.actions.borrow()[0][0..2], ["kill", "SIGTERM"]);
    assert!(manager.job.borrow().is_some());
    assert!(paths.manifest().exists() && paths.plist.exists());
    manager.stubborn.set(false);
    stop(&paths, &manager, STOP_BUDGET).await.unwrap();
    assert!(manager.job.borrow().is_none());
    assert_eq!(manager.actions.borrow().last().unwrap()[0], "bootout");
    assert!(paths.manifest().exists());
}

#[tokio::test]
async fn loaded_stopped_install_is_noop_and_start_failure_preserves_files() {
    let (_temp, paths, plan) = fixture();
    let _lock = lock(&paths).unwrap();
    prepare_files(&paths, &plan).unwrap();
    let manager = FakeManager::default();
    register(&paths, &plan, &manager);
    manager.job.borrow_mut().as_mut().unwrap().pid = None;
    start(&paths, &manager).await.unwrap();
    assert!(manager.actions.borrow().is_empty());
    *manager.job.borrow_mut() = None;
    manager.fail.set(true);
    assert!(start(&paths, &manager).await.is_err());
    assert!(paths.plist.exists() && paths.manifest().exists());
}

#[tokio::test]
async fn repeat_worker_install_keeps_running_pid_and_leaves_stopped_jobs_alone() {
    let (_temp, paths, mut plan) = fixture();
    plan.executable = "/bin/sh".into();
    plan.environment.insert("PATH".into(), MINIMAL_PATH.into());
    {
        let _lock = lock(&paths).unwrap();
        prepare_files(&paths, &plan).unwrap();
    }
    let manager = FakeManager::default();
    let definition = fs::read(&paths.plist).unwrap();
    let manifest = fs::read(paths.manifest()).unwrap();
    register(&paths, &plan, &manager);
    let running = manager.job.borrow().clone().unwrap();
    let command = WorkerAction::Install {
        executable: None,
        working_directory: None,
    };
    let stopped = Job {
        pid: None,
        state: "stopped".into(),
        ..running.clone()
    };
    for job in [Some(running), Some(stopped), None] {
        let pid = job.as_ref().and_then(|job| job.pid);
        *manager.job.borrow_mut() = job;
        let status = apply_action(
            &paths,
            &manager,
            None,
            &command,
            Some((false, Language::English)),
            Some(OsStr::new(MINIMAL_PATH)),
        )
        .await
        .unwrap();
        assert_eq!(status.pid, pid);
        assert_eq!(
            status.install_outcome,
            Some(if pid.is_some() {
                InstallOutcome::Unconfirmed
            } else {
                InstallOutcome::LeftStopped
            })
        );
        assert_eq!(status.plan.as_ref(), Some(&plan));
        assert_eq!(status.provider_availability, Some("unknown"));
        assert!(manager.actions.borrow().is_empty());
    }
    assert_eq!(fs::read(&paths.plist).unwrap(), definition);
    assert_eq!(fs::read(paths.manifest()).unwrap(), manifest);
}

#[tokio::test]
async fn manual_worker_is_detected_without_provider_metadata_or_stopping_it() {
    let (_temp, paths, plan) = fixture();
    let _lock = lock(&paths).unwrap();
    prepare_files(&paths, &plan).unwrap();
    let runtime = PathBuf::from(&plan.environment["XDG_RUNTIME_DIR"]).join("azami-hooks");
    fs::create_dir_all(&runtime).unwrap();
    fs::set_permissions(&runtime, fs::Permissions::from_mode(0o700)).unwrap();
    let receipt = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(runtime.join("receipt.lock"))
        .unwrap();
    let receipt = ExclusiveFileLock::try_acquire(receipt).unwrap();
    let _inherited_descriptor = receipt.duplicate_descriptor().unwrap();
    let manager = FakeManager::default();
    let socket = saved_receipt_socket(&plan).unwrap();
    assert!(receipt_running(&socket).unwrap());
    assert!(matches!(
        start(&paths, &manager).await,
        Err(Error::ForegroundWorker)
    ));
    assert!(manager.actions.borrow().is_empty());
    drop(receipt);
    assert!(!receipt_running(&socket).unwrap());
}

#[tokio::test]
async fn status_rejects_a_different_loaded_definition_or_worker_environment() {
    let (_temp, mut paths, plan) = fixture();
    paths.platform = Platform::Mac;
    paths.plist = paths.home.join("agents/worker.plist");
    let _lock = lock(&paths).unwrap();
    prepare_files(&paths, &plan).unwrap();
    let manager = FakeManager::default();
    register(&paths, &plan, &manager);
    let loaded = manager.job.borrow().clone().unwrap();
    let mut wrong_environment = loaded.clone();
    let home = wrong_environment
        .arguments
        .iter_mut()
        .find(|arg| arg.starts_with("HOME="))
        .unwrap();
    *home = "HOME=/different-home".into();
    for wrong in [
        Job {
            path: paths.home.join("another.plist"),
            ..loaded
        },
        wrong_environment,
    ] {
        *manager.job.borrow_mut() = Some(wrong);
        assert!(matches!(
            describe_registration(&paths, &manager, RegistrationView::Status).await,
            Err(Error::DefinitionConflict)
        ));
    }
}

#[test]
fn launchctl_parser_keeps_only_owned_identity_and_process_evidence() {
    let parsed = parse_job("gui/1/test = {\n path = /test/service.plist\n state = running\n arguments = {\n /usr/bin/env\n -i\n }\n environment = {\n SECRET = do-not-forward\n }\n resource coalition = {\n state = active\n pid = 99\n }\n pid = 42\n}").unwrap();
    assert_eq!(parsed.pid, Some(42));
    assert_eq!(parsed.state, "running");
    assert_eq!(parsed.arguments, ["/usr/bin/env", "-i"]);
    assert!(!format!("{parsed:?}").contains("do-not-forward"));
}

#[test]
fn running_identity_uses_current_process_start_and_never_selected_binary() {
    let text = concat!(
        "{\"event\":\"build_identity\",\"role\":\"worker\",\"pid\":42,\"started_at_unix_ms\":1000,\"version\":\"0.0.2\",\"commit\":\"old\",\"source_state\":\"clean\"}\n",
        "{\"event\":\"build_identity\",\"role\":\"worker\",\"pid\":43,\"started_at_unix_ms\":3000,\"version\":\"0.0.3-dev\",\"commit\":\"new\",\"source_state\":\"clean\"}\n"
    );
    assert!(startup_build(text, 42, 2).is_none());
    assert!(startup_build(text, 43, 4).is_none());
    assert_eq!(startup_build(text, 43, 2).unwrap().version, "0.0.3-dev");
}

async fn wait_for_running_fixture(
    deadline: tokio::time::Instant,
    mut probe: impl AsyncFnMut() -> Result<Option<u32>, Error>,
) -> Result<Option<u32>, Error> {
    use tokio::time::{Instant, sleep_until, timeout_at};

    loop {
        if Instant::now() >= deadline {
            return Ok(None);
        }
        let result = timeout_at(deadline, probe()).await;
        if Instant::now() >= deadline {
            return Ok(None);
        }
        match result {
            Ok(Ok(None)) => {
                sleep_until(deadline.min(Instant::now() + Duration::from_millis(20))).await
            }
            Ok(result) => return result,
            Err(_) => return Ok(None),
        }
    }
}

async fn running_fixture_pid(paths: &Paths, version: &str) -> Result<Option<u32>, Error> {
    // Only the live PID and its startup record are needed here. Use a
    // cancellable launchctl query so the wait can also bound this subprocess.
    let output = tokio::process::Command::new("/bin/launchctl")
        .args(["print", &paths.target()])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .output()
        .await
        .map_err(|_| Error::ManagerUnavailable)?;
    if !output.status.success() {
        return Err(Error::ManagerUnavailable);
    }
    let text = std::str::from_utf8(&output.stdout).map_err(|_| Error::OperationFailed)?;
    let Some(pid) = parse_job(text)?.pid else {
        return Ok(None);
    };
    let paths = paths.clone();
    let version = version.to_owned();
    tokio::task::spawn_blocking(move || {
        running_build(&paths, pid)
            .filter(|build| build.version == version)
            .map(|_| pid)
    })
    .await
    .map_err(|_| Error::OperationFailed)
}

#[tokio::test(start_paused = true)]
async fn launchd_fixture_rejects_missing_and_late_startup_evidence() {
    use tokio::time::{Instant, advance};

    let wait = Duration::from_secs(5);
    let missing =
        wait_for_running_fixture(Instant::now() + wait, async || std::future::pending().await)
            .await;
    assert_eq!(missing.unwrap(), None);
    let no_log = wait_for_running_fixture(Instant::now() + wait, async || Ok(None)).await;
    assert_eq!(no_log.unwrap(), None);

    let observed = Cell::new(false);
    let late = wait_for_running_fixture(Instant::now() + wait, async || {
        advance(wait + Duration::from_millis(1)).await;
        observed.set(true);
        Ok(Some(42))
    })
    .await;
    assert!(observed.get(), "the matching PID was returned by the probe");
    assert_eq!(late.unwrap(), None);
}

/// This test only registers a disposable fixture process under a test label.
/// It never enrolls or starts a real Worker and never uses the real HOME.
#[tokio::test]
#[ignore = "registers a disposable LaunchAgent in the current GUI session"]
async fn disposable_launchd_lifecycle_and_binary_replacement() {
    let (_temp, mut paths, mut plan) = fixture();
    paths.label = format!("org.azami.test.worker-autostart.{}", std::process::id());
    paths.plist = paths
        .home
        .join("Library/LaunchAgents")
        .join(format!("{}.plist", paths.label));
    let manager = Launchctl;
    assert!(
        manager.inspect(&paths).unwrap().is_none(),
        "test label must be unused"
    );
    let _cleanup = core::mem::DropGuard::new(paths.clone(), |paths| {
        let manager = Launchctl;
        if manager.inspect(&paths).ok().flatten().is_some() {
            let _ = manager.action(&["kill".into(), "SIGTERM".into(), paths.target()]);
            let until = Instant::now() + Duration::from_secs(5);
            while manager
                .inspect(&paths)
                .ok()
                .flatten()
                .is_some_and(|job| job.pid.is_some())
                && Instant::now() < until
            {
                std::thread::sleep(Duration::from_millis(100));
            }
            let _ = manager.action(&["bootout".into(), paths.target()]);
        }
    });
    let _lock = lock(&paths).unwrap();
    let executable = paths.home.join("fixture-worker");
    let write_fixture = |version: &str| {
        let script = format!(
            r#"#!/bin/sh
if [ "$1" = '--version' ]; then
  echo 'azami {version}'
  exit 0
fi
trap 'exit 0' TERM INT
exec 2>>"$AZAMI_WORKER_SERVICE_STATE/stderr.log"
printf '{{"event":"build_identity","role":"worker","pid":%s,"started_at_unix_ms":%s000,"version":"{version}","commit":"fixture","source_state":"clean"}}\n' "$$" "$(/bin/date +%s)" >&2
while :; do /bin/sleep 1; done
"#
        );
        let staged = executable.with_extension("next");
        crate::executable_fixture::write_executable(&staged, script, 0o700);
        fs::rename(staged, &executable).unwrap();
    };
    write_fixture("0.0.3-dev");
    plan.executable = executable.clone();
    prepare_files(&paths, &plan).unwrap();
    start(&paths, &manager).await.unwrap();
    let running = async |version: &str| {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        wait_for_running_fixture(deadline, async || {
            running_fixture_pid(&paths, version).await
        })
        .await
        .unwrap()
        .unwrap_or_else(|| panic!("LaunchAgent did not log startup as {version}"))
    };
    let first_pid = running("0.0.3-dev").await;
    let first = status(&paths, &manager).await.unwrap();
    assert!(first.loaded);
    assert_eq!(first.pid, Some(first_pid));
    assert_eq!(first.selected_build.as_deref(), Some("azami 0.0.3-dev"));
    assert_eq!(first.running_build.unwrap().version, "0.0.3-dev");
    start(&paths, &manager).await.unwrap();
    assert_eq!(
        manager.inspect(&paths).unwrap().unwrap().pid,
        Some(first_pid)
    );
    write_fixture("0.0.3-dev-new");
    let replaced = status(&paths, &manager).await.unwrap();
    assert_eq!(
        replaced.selected_build.as_deref(),
        Some("azami 0.0.3-dev-new")
    );
    assert_eq!(replaced.running_build.unwrap().version, "0.0.3-dev");
    restart(&paths, &manager).await.unwrap();
    let restarted_pid = running("0.0.3-dev-new").await;
    assert_ne!(restarted_pid, first_pid);
    let restarted = status(&paths, &manager).await.unwrap();
    assert_eq!(restarted.pid, Some(restarted_pid));
    assert_eq!(restarted.running_build.unwrap().version, "0.0.3-dev-new");
    uninstall(&paths, &manager).await.unwrap();
    assert!(manager.inspect(&paths).unwrap().is_none());
    assert!(paths.log("stderr").exists());
    assert!(!paths.plist.exists());
    let (ok, _, list) = manager.output(&["list".into()]).unwrap();
    assert!(
        ok && !list
            .lines()
            .any(|line| line.split_whitespace().last() == Some(paths.label.as_str()))
    );
    eprintln!("Disposable LaunchAgent removed; exact test label absent from launchctl list.");
}

#[cfg(feature = "bundled-herdr")]
async fn serve_provider_snapshot(
    listener: &tokio::net::UnixListener,
    panes: serde_json::Value,
) -> tokio::io::BufReader<tokio::net::UnixStream> {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    let (stream, _) = listener.accept().await.unwrap();
    let mut subscription = BufReader::new(stream);
    let mut line = String::new();
    subscription.read_line(&mut line).await.unwrap();
    let request: serde_json::Value = serde_json::from_str(&line).unwrap();
    assert_eq!(request["method"], "events.subscribe");
    let response =
        serde_json::json!({"id": request["id"], "result": {"type": "subscription_started"}});
    subscription
        .get_mut()
        .write_all(format!("{response}\n").as_bytes())
        .await
        .unwrap();
    let (stream, _) = listener.accept().await.unwrap();
    let mut snapshot = BufReader::new(stream);
    line.clear();
    snapshot.read_line(&mut line).await.unwrap();
    let request: serde_json::Value = serde_json::from_str(&line).unwrap();
    assert_eq!(request["method"], "session.snapshot");
    let response = serde_json::json!({"id": request["id"], "result": {"type": "session_snapshot", "snapshot": {"panes": panes}}});
    snapshot
        .get_mut()
        .write_all(format!("{response}\n").as_bytes())
        .await
        .unwrap();
    subscription
}

#[cfg(feature = "bundled-herdr")]
fn register_fixture_adapter(paths: &Paths, plan: &Plan) {
    let xdg = plan.environment.get("XDG_CONFIG_HOME").map(Path::new);
    let path = azami_config::user_config_path(xdg, Some(&paths.home)).unwrap();
    azami_config::prepare_worker_adapter(&path, "herdr", true, None).unwrap()().unwrap();
    herdr_registration::register(path.parent().unwrap().parent().unwrap());
}

#[cfg(feature = "bundled-herdr")]
#[tokio::test]
async fn implicit_install_verifies_current_pane_before_saving_the_service() {
    use serde_json::json;
    use tokio::net::UnixListener;

    let (_temp, paths, mut plan) = fixture();
    register_fixture_adapter(&paths, &plan);
    for (source, saved, pane, observed, allowed) in [
        ("default", false, Some("current"), "other", false),
        ("default", false, Some("current"), "current", true),
        ("default", false, None, "other", true),
        ("default", false, Some(" "), "other", true),
        ("default", true, Some("current"), "other", true),
        (
            "AZAMI_WORKER_PROVIDER_SOCKET",
            false,
            Some("current"),
            "other",
            true,
        ),
        (
            "worker.provider_socket",
            false,
            Some("current"),
            "other",
            true,
        ),
        ("HERDR_SOCKET_PATH", false, Some("current"), "other", true),
    ] {
        plan.provider_source = source.into();
        let listener = UnixListener::bind(plan.provider_socket.as_ref().unwrap()).unwrap();
        let (result, _subscription) = tokio::time::timeout(Duration::from_secs(3), async {
            tokio::join!(
                verify_install_provider(&paths, &plan, saved, pane),
                serve_provider_snapshot(&listener, json!([{"pane_id": observed}]))
            )
        })
        .await
        .unwrap();
        if allowed {
            result.unwrap();
        } else {
            assert!(matches!(result, Err(Error::ProviderTargetUnverified)));
        }
        assert!(!paths.manifest().exists());
        assert!(!paths.plist.exists());
        drop(listener);
        fs::remove_file(plan.provider_socket.as_ref().unwrap()).unwrap();
    }

    assert!(matches!(
        verify_install_provider(&paths, &plan, false, Some("current")).await,
        Err(Error::ProviderUnavailable)
    ));
    plan.provider_source = "default".into();
    assert!(matches!(
        verify_install_provider(&paths, &plan, false, Some("current")).await,
        Err(Error::ProviderUnavailable)
    ));
}

#[cfg(feature = "bundled-herdr")]
#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn install_reports_a_stalled_provider_as_unavailable() {
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
    use tokio::net::UnixListener;

    let (_temp, paths, plan) = fixture();
    register_fixture_adapter(&paths, &plan);
    let listener = UnixListener::bind(plan.provider_socket.as_ref().unwrap()).unwrap();
    let stall = async {
        let (stream, _) = listener.accept().await.unwrap();
        let mut connection = BufReader::new(stream);
        let mut request = String::new();
        connection.read_line(&mut request).await.unwrap();
        assert!(request.contains("events.subscribe"));
        // Keep the connection open without sending an observation.
        assert_eq!(connection.read(&mut [0; 1]).await.unwrap(), 0);
    };
    let (result, ()) = tokio::time::timeout(Duration::from_secs(5), async {
        tokio::join!(
            verify_install_provider(&paths, &plan, false, Some("current")),
            stall
        )
    })
    .await
    .unwrap();
    assert!(matches!(result, Err(Error::ProviderUnavailable)));
}

#[cfg(feature = "bundled-herdr")]
async fn provider_available(path: &Path) -> bool {
    crate::worker_service_adapter()
        .unwrap()
        .probe(path, None)
        .await
        .is_ok()
}

#[cfg(feature = "bundled-herdr")]
#[tokio::test]
async fn provider_verification_rejects_plain_socket_and_accepts_late_same_path_herdr() {
    use tokio::io::AsyncWriteExt;
    use tokio::net::UnixListener;
    let temp = tempfile::Builder::new()
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir_in("/tmp")
        .unwrap();
    let socket = temp.path().join("herdr.sock");
    assert!(!provider_available(&socket).await);
    let listener = UnixListener::bind(&socket).unwrap();
    let wrong = async {
        let (mut connection, _) = listener.accept().await.unwrap();
        connection.write_all(b"not Herdr\n").await.unwrap();
    };
    let (available, ()) = tokio::join!(provider_available(&socket), wrong);
    assert!(!available);
    drop(listener);
    fs::remove_file(&socket).unwrap();
    assert!(!provider_available(&socket).await);
    for _ in 0..2 {
        let listener = UnixListener::bind(&socket).unwrap();
        let serve = serve_provider_snapshot(&listener, serde_json::json!([]));
        let (available, _subscription) = tokio::time::timeout(Duration::from_secs(3), async {
            tokio::join!(provider_available(&socket), serve)
        })
        .await
        .unwrap();
        assert!(available);
        drop(listener);
        fs::remove_file(&socket).unwrap();
    }
}

#[tokio::test]
async fn restart_rejects_a_symlinked_log_before_stopping_the_process() {
    let (_temp, paths, mut plan) = fixture();
    plan.executable = "/bin/sh".into();
    let _lock = lock(&paths).unwrap();
    prepare_files(&paths, &plan).unwrap();
    let manager = FakeManager::default();
    register(&paths, &plan, &manager);
    let foreign = paths.home.join("unrelated");
    fs::write(&foreign, "unchanged").unwrap();
    fs::remove_file(paths.log("stderr")).unwrap();
    std::os::unix::fs::symlink(&foreign, paths.log("stderr")).unwrap();
    assert!(matches!(
        restart(&paths, &manager).await,
        Err(Error::DefinitionConflict)
    ));
    assert!(manager.actions.borrow().is_empty());
    assert_eq!(fs::read_to_string(foreign).unwrap(), "unchanged");
}

#[tokio::test]
async fn restart_cannot_signal_a_label_replaced_after_the_initial_lookup() {
    check_restart_rejects_replaced_label("running", Some(12345), 2).await;
}

#[tokio::test]
async fn restart_cannot_kickstart_a_label_replaced_after_stop_confirmation() {
    check_restart_rejects_replaced_label("stopped", None, 3).await;
}

async fn check_restart_rejects_replaced_label(state: &str, pid: Option<u32>, inspection: usize) {
    let (_temp, paths, mut plan) = fixture();
    plan.executable = "/bin/sh".into();
    let _lock = lock(&paths).unwrap();
    prepare_files(&paths, &plan).unwrap();
    let manager = FakeManager::default();
    register(&paths, &plan, &manager);
    {
        let mut job = manager.job.borrow_mut();
        let job = job.as_mut().unwrap();
        job.pid = pid;
        job.state = state.into();
        let mut foreign = job.clone();
        foreign.arguments = vec!["/usr/bin/true".into()];
        manager
            .replace_on_inspection
            .replace(Some((inspection, foreign)));
    }
    assert!(matches!(
        restart(&paths, &manager).await,
        Err(Error::DefinitionConflict)
    ));
    assert!(manager.actions.borrow().is_empty());
}

/// Uses explicitly supplied builds and an unreachable disposable server endpoint.
/// Credentials are synthetic and are stored only in the disposable HOME.
#[tokio::test]
#[ignore = "starts a real isolated Worker under a disposable LaunchAgent label"]
async fn integrated_worker_build_identity_after_replacement() {
    exercise_worker_identity(true).await;
}

#[tokio::test]
#[ignore = "starts a real isolated Worker under a disposable LaunchAgent label"]
async fn integrated_worker_identity_survives_log_retention() {
    exercise_worker_identity(false).await;
}

async fn exercise_worker_identity(require_replacement: bool) {
    use azami_config::{CredentialScope, CredentialStore, CredentialTarget, OsKeyring};
    let original = PathBuf::from(
        std::env::var_os("AZAMI_TEST_WORKER_BINARY").expect("supply original binary"),
    );
    let replacement = if require_replacement {
        PathBuf::from(
            std::env::var_os("AZAMI_TEST_WORKER_REPLACEMENT").expect("supply replacement binary"),
        )
    } else {
        original.clone()
    };
    assert!(original.is_absolute() && replacement.is_absolute());
    let temp = tempfile::Builder::new()
        .prefix("azami-worker-test-")
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir_in("/tmp")
        .unwrap();
    let home = temp.path().canonicalize().unwrap();
    let paths = Paths::new(
        home.clone(),
        nix::unistd::Uid::effective().as_raw(),
        format!("org.azami.test.worker-identity.{}", std::process::id()),
    );
    let manager = Launchctl;
    assert!(manager.inspect(&paths).unwrap().is_none());
    let _cleanup = core::mem::DropGuard::new(paths.clone(), |paths| {
        let manager = Launchctl;
        if manager.inspect(&paths).ok().flatten().is_some() {
            let _ = manager.action(&["kill".into(), "SIGTERM".into(), paths.target()]);
            let deadline = Instant::now() + STOP_BUDGET;
            while manager
                .inspect(&paths)
                .ok()
                .flatten()
                .is_some_and(|job| job.pid.is_some())
                && Instant::now() < deadline
            {
                std::thread::sleep(Duration::from_millis(100));
            }
            let _ = manager.action(&["bootout".into(), paths.target()]);
        }
    });
    let _lock = lock(&paths).unwrap();
    // Reserve this endpoint without running a server. No request reaches a daily server.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let target = CredentialTarget::new(&origin, CredentialScope::Worker).unwrap();
    let store = CredentialStore::new(
        azami_config::credential_directory(None, Some(&home)),
        OsKeyring,
    );
    store
        .save_enrollment(&target, Ok("isolated-worker-test-input".into()))
        .unwrap();
    let origin_path = super::super::worker_origin_path(None, Some(&home)).unwrap();
    azami_config::save_worker_origin(&origin_path, &origin).unwrap();
    let executable = home.join("azami");
    crate::executable_fixture::copy_executable(&original, &executable);
    fs::set_permissions(&executable, fs::Permissions::from_mode(0o700)).unwrap();
    let plan = Plan {
        executable: executable.clone(),
        config: None,
        working_directory: home.clone(),
        provider_socket: Some(home.join("late-herdr.sock")),
        provider_source: "default".into(),
        interactive: false,
        environment: BTreeMap::from([
            ("HOME".into(), string(&home).unwrap()),
            ("PATH".into(), "/usr/bin:/bin:/usr/sbin:/sbin".into()),
            (
                "XDG_RUNTIME_DIR".into(),
                string(&home.join("runtime")).unwrap(),
            ),
            (
                WORKER_PROVIDER_SOCKET_ENV.into(),
                string(&home.join("late-herdr.sock")).unwrap(),
            ),
        ]),
    };
    prepare_files(&paths, &plan).unwrap();
    start(&paths, &manager).await.unwrap();
    async fn wait_identity(paths: &Paths, manager: &Launchctl) -> Status {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let value = status(paths, manager).await.unwrap();
            if value.running_build.is_some() {
                return value;
            }
            assert!(
                Instant::now() < deadline,
                "real Worker must publish its startup identity"
            );
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }
    let before = wait_identity(&paths, &manager).await;
    if !require_replacement {
        for _ in 0..3 {
            let began = Instant::now();
            if let Err(error) = restart(&paths, &manager).await {
                let startup = fs::read_to_string(paths.log("startup")).unwrap_or_default();
                assert!(!startup.contains("isolated-worker-test-input"));
                panic!(
                    "rapid restart failed after {:?}: {error:?}; startup: {startup}",
                    began.elapsed()
                );
            }
        }
    }
    let before = if require_replacement {
        before
    } else {
        wait_identity(&paths, &manager).await
    };

    assert_no_terminal_notices(&paths);
    assert_eq!(before.running_build.as_ref().unwrap().version, "0.0.3-dev");
    assert_eq!(before.state, "running");
    assert_eq!(before.provider_availability, None);
    assert_eq!(before.server_connection, "unknown");
    assert_eq!(
        before.server_connection_log_events,
        ["worker_connection_lost", "worker_reconnected"]
    );
    assert!(
        fs::metadata(paths.state.join("running-build.json"))
            .unwrap()
            .len()
            < 4096
    );
    fs::write(paths.log("stderr"), b"startup log entry has been retired\n").unwrap();
    fs::write(paths.state.join("stderr.log.1"), b"previous diagnostics\n").unwrap();
    let retained = status(&paths, &manager).await.unwrap();
    assert_eq!(
        serde_json::to_value(&retained.running_build).unwrap(),
        serde_json::to_value(&before.running_build).unwrap()
    );
    let staged = home.join("azami.next");
    crate::executable_fixture::copy_executable(&replacement, &staged);
    fs::set_permissions(&staged, fs::Permissions::from_mode(0o700)).unwrap();
    fs::rename(&staged, &executable).unwrap();
    let swapped = status(&paths, &manager).await.unwrap();
    assert_eq!(swapped.pid, before.pid);
    if require_replacement {
        assert_ne!(
            swapped.selected_build, before.selected_build,
            "supply distinguishable builds"
        );
    }
    assert_eq!(
        serde_json::to_value(&swapped.running_build).unwrap(),
        serde_json::to_value(&before.running_build).unwrap()
    );
    if let Err(error) = restart(&paths, &manager).await {
        let diagnostic = fs::read_to_string(paths.log("stderr")).unwrap_or_default();
        assert!(!diagnostic.contains("isolated-worker-test-input"));
        let startup = fs::read_to_string(paths.log("startup")).unwrap_or_default();
        assert!(!startup.contains("isolated-worker-test-input"));
        panic!(
            "isolated restart failed: {error:?}; fixture diagnostics: {diagnostic}; startup: {startup}"
        );
    }
    let after = wait_identity(&paths, &manager).await;
    assert_ne!(after.pid, before.pid);
    assert_eq!(after.state, "running");
    if require_replacement {
        assert_ne!(
            serde_json::to_value(&after.running_build).unwrap(),
            serde_json::to_value(&before.running_build).unwrap()
        );
    }
    assert_eq!(after.selected_build, swapped.selected_build);
    let running = after.running_build.as_ref().unwrap();
    assert!(
        after
            .selected_build
            .as_ref()
            .unwrap()
            .contains(&running.commit)
    );
    assert!(
        after
            .selected_build
            .as_ref()
            .unwrap()
            .contains(&running.source_state)
    );
    for file in [paths.manifest(), paths.plist.clone(), paths.log("stderr")] {
        let content = fs::read_to_string(file).unwrap();
        assert!(!content.contains("isolated-worker-test-input"));
    }
    for value in [&before, &swapped, &after] {
        render_status(std::io::stdout().lock(), value, true, Language::English).unwrap();
    }
    uninstall(&paths, &manager).await.unwrap();
    assert_no_terminal_notices(&paths);
    let (ok, _, list) = manager.output(&["list".into()]).unwrap();
    assert!(
        ok && !list
            .lines()
            .any(|line| line.split_whitespace().last() == Some(paths.label.as_str()))
    );
    assert!(manager.inspect(&paths).unwrap().is_none());
    assert!(store.resolve(&target).unwrap().is_some());
    assert!(paths.log("stderr").exists());
    eprintln!(
        "Real isolated Worker stopped; test label absent; fixture enrollment and logs retained until temporary HOME cleanup."
    );
}

#[cfg(feature = "bundled-herdr")]
#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn file_created_while_waiting_for_herdr_is_not_replaced() {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    let (_temp, paths, plan) = fixture();
    let _lock = lock(&paths).unwrap();
    let manager = FakeManager::default();
    assert!(owned(&paths, &manager).unwrap().0.is_none());
    let listener = tokio::net::UnixListener::bind(plan.provider_socket.as_ref().unwrap()).unwrap();
    let probe = async {
        assert!(provider_available(plan.provider_socket.as_ref().unwrap()).await);
        assert!(matches!(
            prepare_files(&paths, &plan),
            Err(Error::DefinitionConflict)
        ));
    };
    let herdr = async {
        let (stream, _) = listener.accept().await.unwrap();
        let mut subscription = BufReader::new(stream);
        let mut request = String::new();
        subscription.read_line(&mut request).await.unwrap();
        // This happens after the install preflight and before Herdr replies.
        directory(paths.plist.parent().unwrap(), paths.uid, false).unwrap();
        create_new_file(&paths.plist, b"independently installed").unwrap();
        subscription
            .get_mut()
            .write_all(
                b"{\"id\":\"observations\",\"result\":{\"type\":\"subscription_started\"}}\n",
            )
            .await
            .unwrap();
        let (stream, _) = listener.accept().await.unwrap();
        let mut snapshot = BufReader::new(stream);
        request.clear();
        snapshot.read_line(&mut request).await.unwrap();
        snapshot.get_mut().write_all(b"{\"id\":\"snapshot\",\"result\":{\"type\":\"session_snapshot\",\"snapshot\":{\"panes\":[]}}}\n").await.unwrap();
        subscription
    };
    let ((), _subscription) =
        tokio::time::timeout(Duration::from_secs(3), async { tokio::join!(probe, herdr) })
            .await
            .unwrap();
    assert_eq!(fs::read(&paths.plist).unwrap(), b"independently installed");
    assert!(manager.actions.borrow().is_empty());
}

#[tokio::test]
async fn changed_during_stop_is_retained_without_deletion() {
    let (_temp, paths, plan) = fixture();
    let _lock = lock(&paths).unwrap();
    prepare_files(&paths, &plan).unwrap();
    let manager = FakeManager::default();
    register(&paths, &plan, &manager);
    *manager.replace_on_bootout.borrow_mut() = Some((
        paths.plist.clone(),
        b"independent edit during stop".to_vec(),
    ));
    let retained = uninstall(&paths, &manager).await.unwrap();
    assert_eq!(retained.len(), 2);
    assert_eq!(
        fs::read(&retained[0]).unwrap(),
        b"independent edit during stop"
    );
    assert!(!paths.plist.exists());
    assert!(!paths.manifest().exists());
    assert!(manager.job.borrow().is_none());
}

#[test]
fn edits_through_open_descriptor_survive_retirement() {
    let (_temp, paths, plan) = fixture();
    let _lock = lock(&paths).unwrap();
    prepare_files(&paths, &plan).unwrap();
    let mut original = OpenOptions::new().write(true).open(&paths.plist).unwrap();
    let held = retain_file(&paths, &paths.plist).unwrap().unwrap();
    create_new_file(&paths.plist, b"new independent definition").unwrap();
    original.set_len(0).unwrap();
    original
        .write_all(b"late edit through open descriptor")
        .unwrap();
    drop(original);
    assert_eq!(
        fs::read(held).unwrap(),
        b"late edit through open descriptor"
    );
    assert_eq!(
        fs::read(&paths.plist).unwrap(),
        b"new independent definition"
    );
}

fn assert_no_terminal_notices(paths: &Paths) {
    for stream in ["stdout", "stderr"] {
        for suffix in ["", ".1"] {
            let log =
                fs::read_to_string(paths.state.join(format!("{stream}.log{suffix}"))).unwrap();
            for notice in [
                "Worker connected and running",
                "Worker is not connected yet",
                "Worker connection interrupted",
                "Worker connection restored",
                "Stopping Worker",
                "Keep this terminal open",
                "Worker が接続し",
                "Worker はまだ接続できていません",
                "Worker の接続が途切れました",
                "Worker の接続が復旧しました",
                "Worker を停止しています",
                "この端末を開いたまま",
            ] {
                assert!(
                    !log.contains(notice),
                    "terminal notice must not enter managed logs"
                );
            }
        }
    }
}

#[tokio::test]
async fn legacy_worker_definition_status_explains_cutover_without_mutation() {
    let (_temp, paths, plan) = fixture();
    let _lock = lock(&paths).unwrap();
    prepare_files(&paths, &plan).unwrap();
    let current = fs::read_to_string(&paths.plist).unwrap();
    assert!(current.contains("<string>worker</string><string>start</string>"));
    let legacy = current.replace(
        "<string>worker</string><string>start</string>",
        "<string>worker</string>",
    );
    fs::write(&paths.plist, &legacy).unwrap();
    let mut manifest: Manifest =
        serde_json::from_slice(&fs::read(paths.manifest()).unwrap()).unwrap();
    manifest.plist_sha256 = digest(legacy.as_bytes());
    fs::write(paths.manifest(), serde_json::to_vec(&manifest).unwrap()).unwrap();
    let manager = FakeManager::default();
    let error = status(&paths, &manager).await.err().unwrap();
    assert!(matches!(error, Error::DefinitionConflict));
    for language in [Language::English, Language::Japanese] {
        let failure = Failure::Service(Error::DefinitionConflict);
        let report = failure.terminal_report(language);
        assert!(report.message.contains("azami node delete"));
        assert!(report.message.contains("azami node add SERVER"));
    }
    assert_eq!(fs::read_to_string(&paths.plist).unwrap(), legacy);
    assert!(manager.actions.borrow().is_empty());
}

#[test]
fn registered_worker_arguments_use_explicit_start() {
    let (_temp, paths, mut plan) = fixture();
    plan.config = Some(paths.home.join("worker.toml"));
    let args = arguments(&paths, &plan).unwrap();
    let start = args
        .iter()
        .position(|arg| arg == &plan.executable.to_string_lossy())
        .unwrap();
    assert_eq!(&args[start + 1..start + 4], ["worker", "start", "--config"]);
}

#[test]
fn launchctl_after_login_lwcr_preserves_top_level_process_evidence() {
    let job = parse_job(include_str!("fixtures/launchctl-after-login.txt")).unwrap();
    assert_eq!(job.state, "running");
    assert_eq!(job.pid, Some(4242));
    assert_eq!(
        job.path,
        PathBuf::from("/Users/example/Library/LaunchAgents/org.azami.worker.plist")
    );
    assert_eq!(
        job.arguments,
        [
            "/usr/bin/env",
            "-i",
            "AZAMI_WORKER_PROVIDER_SOCKET=/Users/example/.config/herdr/sessions/main/herdr.sock",
            "HOME=/Users/example",
            "PATH=/Users/example/.local/bin:/usr/bin:/bin",
            "XDG_CONFIG_HOME=/Users/example/.config",
            "AZAMI_WORKER_SERVICE_STATE=/Users/example/Library/Application Support/azami/org.azami.worker",
            "/Users/example/.local/bin/azami",
            "worker",
            "start",
        ]
    );
}

#[tokio::test]
async fn missing_pid_never_allows_restart_or_uninstall_without_stopped_evidence() {
    let (_temp, paths, plan) = fixture();
    fs::create_dir_all(plan.executable.parent().unwrap()).unwrap();
    crate::executable_fixture::write_executable(&plan.executable, "#!/bin/sh\nexit 0\n", 0o700);
    let _lock = lock(&paths).unwrap();
    prepare_files(&paths, &plan).unwrap();
    let manager = FakeManager::default();
    for state in ["running", "unknown", ""] {
        register(&paths, &plan, &manager);
        {
            let mut job = manager.job.borrow_mut();
            let job = job.as_mut().unwrap();
            job.pid = None;
            job.state = state.into();
        }
        assert!(matches!(
            restart(&paths, &manager).await,
            Err(Error::ManagerUnavailable)
        ));
        assert!(matches!(
            uninstall(&paths, &manager).await,
            Err(Error::ManagerUnavailable)
        ));
        assert!(manager.actions.borrow().is_empty());
        assert!(paths.plist.exists() && paths.manifest().exists());
    }
    register(&paths, &plan, &manager);
    manager.unknown_after_kill.set(true);
    assert!(matches!(
        stop(&paths, &manager, Duration::ZERO).await,
        Err(Error::ManagerUnavailable)
    ));
    assert_eq!(manager.actions.borrow().len(), 1);
    assert_eq!(manager.actions.borrow()[0][0], "kill");
    assert!(paths.plist.exists() && paths.manifest().exists());
    manager.job.borrow_mut().as_mut().unwrap().state = "stopped".into();
    uninstall(&paths, &manager).await.unwrap();
    assert!(!paths.plist.exists() && !paths.manifest().exists());
}

#[tokio::test]
async fn installation_refreshes_only_a_job_whose_process_disappeared() {
    let (_temp, paths, plan) = fixture();
    let _lock = lock(&paths).unwrap();
    prepare_files(&paths, &plan).unwrap();
    let manager = FakeManager::default();
    register(&paths, &plan, &manager);
    let (manifest, job) = owned(&paths, &manager).unwrap();
    let manifest = manifest.unwrap();
    let mut job = job.unwrap();
    let inspected = manager.inspections.get();

    job.pid = Some(std::process::id());
    let live = describe_started_registration(&paths, &manager, manifest.clone(), job.clone())
        .await
        .unwrap();
    assert_eq!(live.pid, Some(std::process::id()));
    assert_eq!(manager.inspections.get(), inspected);

    job.pid = Some(u32::MAX);
    {
        let mut current = manager.job.borrow_mut();
        let current = current.as_mut().unwrap();
        current.pid = None;
        current.state = "stopped".into();
    }
    let stopped = describe_started_registration(&paths, &manager, manifest, job)
        .await
        .unwrap();
    assert_eq!(stopped.pid, None);
    assert_eq!(stopped.state, "stopped");
    assert_eq!(manager.inspections.get(), inspected + 1);
}

#[tokio::test]
async fn worker_install_renders_the_outcome_in_each_language() {
    let (_temp, paths, plan) = fixture();
    let manager = FakeManager::default();
    let _lock = lock(&paths).unwrap();
    prepare_files(&paths, &plan).unwrap();
    register(&paths, &plan, &manager);
    let mut status = describe_registration(&paths, &manager, RegistrationView::Inspect)
        .await
        .unwrap();
    for (language, outcomes) in [
        (
            Language::English,
            [
                "The Worker is already running the selected executable.",
                "Switched the Worker to the selected executable.",
                "Could not confirm the Worker switch. Check azami node show.",
                "The Worker is still stopped.",
            ],
        ),
        (
            Language::Japanese,
            [
                "Worker は選択済みの実行ファイルで動作しています。",
                "Worker を選択した実行ファイルに切り替えました。",
                "Worker の切り替えを確認できませんでした。azami node show を実行してください。",
                "Worker は停止したままです。",
            ],
        ),
    ] {
        for (outcome, expected) in [
            InstallOutcome::Unchanged,
            InstallOutcome::Switched,
            InstallOutcome::Unconfirmed,
            InstallOutcome::LeftStopped,
        ]
        .into_iter()
        .zip(outcomes)
        {
            status.install_outcome = None;
            let stopped = outcome == InstallOutcome::LeftStopped;
            status.state = if stopped { "stopped" } else { "running" }.into();
            status.pid = (!stopped).then_some(12345);
            let mut baseline = Vec::new();
            render_status(&mut baseline, &status, false, language).unwrap();
            let baseline = String::from_utf8(baseline).unwrap();
            let old_status = baseline
                .lines()
                .find(|line| line.contains("(pid:"))
                .unwrap();
            println!("Before: {old_status}");

            status.install_outcome = Some(outcome);
            let mut rendered = Vec::new();
            render_status(&mut rendered, &status, false, language).unwrap();
            let rendered = String::from_utf8(rendered).unwrap();
            let (line, remainder) = rendered.split_once('\n').unwrap();
            assert_eq!(line, expected);
            assert_eq!(remainder, baseline);
            println!("After: {line}");
        }
    }
}

#[tokio::test]
async fn launchd_refuses_an_overlong_saved_receipt_socket_before_manager_actions() {
    let (_temp, paths, mut plan) = fixture();
    plan.executable = "/bin/sh".into();
    let runtime = paths.home.join("r".repeat(160));
    plan.environment
        .insert("XDG_RUNTIME_DIR".into(), string(&runtime).unwrap());
    let _lock = lock(&paths).unwrap();
    prepare_files(&paths, &plan).unwrap();
    let manager = FakeManager::default();

    let start_error = Failure::Service(start(&paths, &manager).await.map(|_| ()).unwrap_err());
    register(&paths, &plan, &manager);
    let restart_error = Failure::Service(restart(&paths, &manager).await.unwrap_err());
    for failure in [start_error, restart_error] {
        let report = failure.report();
        assert_eq!(report.code, "worker_receipt_socket_path_too_long");
        assert_eq!(report.exit_code, 78);
        assert!(report.message.contains(runtime.to_str().unwrap()));
        assert!(report.message.contains("saved Worker service"));
        assert!(report.message.contains("leaves the saved setting in place"));
        assert!(report.message.contains("shorter XDG_RUNTIME_DIR"));
        assert!(report.message.contains("azami node delete"));
        assert!(report.message.contains("azami node add SERVER"));
        let japanese = failure.terminal_report(Language::Japanese);
        assert!(japanese.message.contains("保存済み設定はそのまま"));
        assert!(japanese.message.contains("azami node delete"));
        assert!(japanese.message.contains("azami node add SERVER"));
    }
    assert!(manager.actions.borrow().is_empty());
    assert_eq!(manager.job.borrow().as_ref().unwrap().pid, Some(12345));
    let observed = status(&paths, &manager).await.unwrap();
    assert!(observed.installed && observed.loaded);
    assert_eq!(observed.state, "running");
    assert_eq!(observed.pid, Some(12345));
    assert!(observed.managed.is_none());
    assert!(observed.log_commands[0].starts_with("tail -n 100"));
    assert!(!runtime.exists());
}

#[test]
fn delivery_executable_uses_the_supervisors_pinned_child() {
    let (_temp, paths, _) = fixture();
    directory(&paths.state, paths.uid, true).unwrap();
    let image = tempfile::tempdir_in(&paths.state).unwrap();
    let executable = image.path().join("azami");
    fs::copy("/bin/sleep", &executable).unwrap();
    fs::set_permissions(&executable, fs::Permissions::from_mode(0o500)).unwrap();
    let mut child = Command::new(&executable).arg("10").spawn().unwrap();
    let parent = std::process::id();
    let actual = delivery_executable(&paths, parent, child.id());
    let unrelated_parent = delivery_executable(&paths, child.id(), child.id());
    child.kill().unwrap();
    child.wait().unwrap();

    assert_eq!(actual.as_deref(), Some(executable.as_path()));
    assert_eq!(unrelated_parent, None);
    assert_eq!(delivery_executable(&paths, parent, child.id()), None);
}

#[tokio::test]
async fn worker_status_distinguishes_delivery_and_supervisor_builds() {
    let (_temp, paths, _) = fixture();
    let mut status =
        describe_registration(&paths, &FakeManager::default(), RegistrationView::Inspect)
            .await
            .unwrap();
    status.running_build = Some(Build {
        version: "0.0.3-dev".into(),
        commit: "older".into(),
        source_state: "clean".into(),
    });
    status.delivery_build = Some("azami 0.0.3-dev (commit newer; source clean)".into());

    let render = |status: &Status, language| {
        let mut output = Vec::new();
        render_status(&mut output, status, false, language).unwrap();
        String::from_utf8(output).unwrap()
    };
    for (language, delivery, supervisor) in [
        (
            Language::English,
            "Running delivery Worker build",
            "Supervisor build (retained until service restart)",
        ),
        (
            Language::Japanese,
            "配送中の Worker の版",
            "親の常駐プロセスの版（サービスを再起動するまで継続）",
        ),
    ] {
        let output = render(&status, language);
        assert!(output.contains(&format!(
            "{delivery}: azami 0.0.3-dev (commit newer; source clean)"
        )));
        assert!(output.contains(&format!("{supervisor}: 0.0.3-dev (older clean)")));
    }

    let json = serde_json::to_value(&status).unwrap();
    assert_eq!(json["running_build"]["commit"], "older");
    assert_eq!(
        json["delivery_build"],
        status.delivery_build.as_deref().unwrap()
    );

    status.delivery_build = Some("azami 0.0.3-dev (commit older; source clean)".into());
    assert!(!render(&status, Language::English).contains("Supervisor build"));

    status.delivery_build = None;
    let output = render(&status, Language::English);
    assert!(output.contains("Running delivery Worker build: unknown"));
    assert!(
        output
            .contains("Supervisor build (retained until service restart): 0.0.3-dev (older clean)")
    );
    assert!(
        serde_json::to_value(&status)
            .unwrap()
            .get("delivery_build")
            .is_none()
    );
}

#[cfg(target_os = "linux")]
#[test]
fn setup_display_name_works_without_a_user_service_manager() {
    let (_temp, paths, plan) = fixture();
    let paths = Paths::linux(paths.home, paths.uid);
    let manager = FakeManager {
        unavailable: Cell::new(true),
        ..FakeManager::default()
    };

    let (config, _, managed) = setup_name_context_for(&paths, &manager).unwrap();
    assert!(config.is_none());
    assert!(!managed);

    let _guard = lock(&paths).unwrap();
    prepare_files(&paths, &plan).unwrap();
    assert!(matches!(
        setup_name_context_for(&paths, &manager),
        Err(Error::ManagerUnavailable)
    ));
}
