use super::*;
use std::cell::{Cell, RefCell};

#[derive(Default)]
struct FakeManager {
    job: RefCell<Option<Job>>,
    actions: RefCell<Vec<Vec<String>>>,
    fail: Cell<bool>,
    stubborn: Cell<bool>,
}

impl Manager for FakeManager {
    fn inspect(&self, _: &Paths) -> Result<Option<Job>, Error> {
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
                }
            }
            "bootout" => *self.job.borrow_mut() = None,
            _ => {}
        }
        Ok(())
    }
}

fn fixture() -> (tempfile::TempDir, Paths, Plan) {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().canonicalize().unwrap();
    fs::set_permissions(&home, fs::Permissions::from_mode(0o700)).unwrap();
    let paths = Paths::new(
        home.clone(),
        nix::unistd::Uid::effective().as_raw(),
        "org.azami.test.worker-autostart".into(),
    );
    let plan = Plan {
        executable: home.join("bin/azami & development"),
        config: None,
        working_directory: home.clone(),
        provider_socket: home.join("herdr.sock"),
        provider_source: "default".into(),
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
    receipt.lock().unwrap();
    let manager = FakeManager::default();
    assert!(receipt_running(&plan).unwrap());
    assert!(matches!(
        start(&paths, &manager).await,
        Err(Error::ForegroundWorker)
    ));
    assert!(manager.actions.borrow().is_empty());
    drop(receipt);
    assert!(!receipt_running(&plan).unwrap());
}

#[test]
fn launchctl_parser_keeps_only_owned_identity_and_process_evidence() {
    let parsed = parse_job("gui/1/test = {\n path = /test/service.plist\n state = running\n arguments = {\n /usr/bin/env\n -i\n }\n environment = {\n SECRET = do-not-forward\n }\n pid = 42\n}").unwrap();
    assert_eq!(parsed.pid, Some(42));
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

/// This test only registers a disposable fixture process under a test label.
/// It never enrolls or starts a real Worker and never uses the real HOME.
#[tokio::test]
#[ignore = "registers a disposable LaunchAgent in the current GUI session"]
async fn disposable_launchd_lifecycle_and_binary_replacement() {
    struct Cleanup(Paths);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let manager = Launchctl;
            if manager.inspect(&self.0).ok().flatten().is_some() {
                let _ = manager.action(&["kill".into(), "SIGTERM".into(), self.0.target()]);
                let until = Instant::now() + Duration::from_secs(5);
                while manager
                    .inspect(&self.0)
                    .ok()
                    .flatten()
                    .is_some_and(|job| job.pid.is_some())
                    && Instant::now() < until
                {
                    std::thread::sleep(Duration::from_millis(100));
                }
                let _ = manager.action(&["bootout".into(), self.0.target()]);
            }
        }
    }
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
    let _cleanup = Cleanup(paths.clone());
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
printf '{{"event":"build_identity","role":"worker","pid":%s,"started_at_unix_ms":%s000,"version":"{version}","commit":"fixture","source_state":"clean"}}\n' "$$" "$(/bin/date +%s)" >&2
while :; do /bin/sleep 1; done
"#
        );
        atomic_write(&executable, script.as_bytes()).unwrap();
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o700)).unwrap();
    };
    write_fixture("0.0.3-dev");
    plan.executable = executable.clone();
    prepare_files(&paths, &plan).unwrap();
    start(&paths, &manager).await.unwrap();
    let first = status(&paths, &manager).await.unwrap();
    assert!(first.loaded && first.pid.is_some());
    assert_eq!(first.selected_build.as_deref(), Some("azami 0.0.3-dev"));
    // The startup log may follow launchd's PID publication.
    tokio::time::sleep(Duration::from_millis(200)).await;
    let first = status(&paths, &manager).await.unwrap();
    assert_eq!(first.running_build.unwrap().version, "0.0.3-dev");
    start(&paths, &manager).await.unwrap();
    assert_eq!(manager.inspect(&paths).unwrap().unwrap().pid, first.pid);
    write_fixture("0.0.3-dev-new");
    let replaced = status(&paths, &manager).await.unwrap();
    assert_eq!(
        replaced.selected_build.as_deref(),
        Some("azami 0.0.3-dev-new")
    );
    assert_eq!(replaced.running_build.unwrap().version, "0.0.3-dev");
    restart(&paths, &manager).await.unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    let restarted = status(&paths, &manager).await.unwrap();
    assert_ne!(restarted.pid, first.pid);
    assert_eq!(restarted.running_build.unwrap().version, "0.0.3-dev-new");
    stop(&paths, &manager, STOP_BUDGET).await.unwrap();
    fs::remove_file(&paths.plist).unwrap();
    fs::remove_file(paths.manifest()).unwrap();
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

#[tokio::test]
async fn provider_verification_rejects_plain_socket_and_accepts_late_same_path_herdr() {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio::net::UnixListener;
    let temp = tempfile::tempdir().unwrap();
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
        let serve = async {
            let (stream, _) = listener.accept().await.unwrap();
            let mut subscription = BufReader::new(stream);
            let mut line = String::new();
            subscription.read_line(&mut line).await.unwrap();
            let request: serde_json::Value = serde_json::from_str(&line).unwrap();
            assert_eq!(request["method"], "events.subscribe");
            let response = serde_json::json!({"id": request["id"], "result": {"type": "subscription_started"}});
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
            let response = serde_json::json!({"id": request["id"], "result": {"type": "session_snapshot", "snapshot": {"panes": []}}});
            snapshot
                .get_mut()
                .write_all(format!("{response}\n").as_bytes())
                .await
                .unwrap();
            subscription
        };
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
