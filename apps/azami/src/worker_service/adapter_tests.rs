use super::*;
use std::cell::{Cell, RefCell};

use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::UnixListener,
};

struct FakeManager<'a> {
    paths: &'a Paths,
    job: RefCell<Option<Job>>,
    actions: RefCell<Vec<String>>,
    fail_bootstrap: Cell<bool>,
    needs_reload: Cell<bool>,
}

impl Manager for FakeManager<'_> {
    fn inspect(&self, _: &Paths) -> Result<Option<Job>, Error> {
        if self.needs_reload.get() {
            return Err(Error::DefinitionConflict);
        }
        Ok(self.job.borrow().clone())
    }

    fn inspect_update(&self, _: &Paths) -> Result<Option<Job>, Error> {
        Ok(self.job.borrow().clone())
    }

    fn action(&self, args: &[String]) -> Result<(), Error> {
        let action = args[0].as_str();
        self.actions.borrow_mut().push(action.into());
        if action == "bootstrap" && self.fail_bootstrap.get() {
            return Err(Error::StartFailed);
        }
        if action == "daemon-reload" {
            self.needs_reload.set(false);
        }
        let mut job = self.job.borrow_mut();
        match action {
            "stop" | "kill" => {
                let old = job.as_mut().unwrap();
                old.pid = None;
                old.state = "stopped".into();
            }
            "bootout" => *job = None,
            "daemon-reload" | "bootstrap" | "start" => {
                let manifest: Manifest =
                    serde_json::from_slice(&fs::read(self.paths.manifest()).unwrap()).unwrap();
                let definition = fs::read(&self.paths.plist).unwrap();
                assert_eq!(manifest.plist_sha256, digest(&definition));
                assert_eq!(definition, plist(self.paths, &manifest.plan).unwrap());
                let running = action != "daemon-reload";
                *job = Some(Job {
                    path: self.paths.plist.clone(),
                    arguments: arguments(self.paths, &manifest.plan).unwrap(),
                    pid: running.then_some(std::process::id()),
                    state: if running { "running" } else { "stopped" }.into(),
                });
            }
            "kickstart" => {
                let loaded = job.as_mut().unwrap();
                loaded.pid = Some(std::process::id());
                loaded.state = "running".into();
            }
            _ => {}
        }
        Ok(())
    }
}

fn fixture(platform: Platform) -> (tempfile::TempDir, Paths, Plan) {
    let home = tempfile::Builder::new()
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir_in("/tmp")
        .unwrap();
    let root = home.path().canonicalize().unwrap();
    let uid = nix::unistd::Uid::effective().as_raw();
    let paths = match platform {
        Platform::Linux => Paths::linux(root.clone(), uid),
        Platform::Mac => Paths {
            platform,
            uid,
            home: root.clone(),
            label: "org.azami.test.adapter-service".into(),
            state: root.join("state"),
            plist: root.join("agents/test.plist"),
        },
    };
    let mut plan = Plan {
        executable: "/bin/sh".into(),
        config: Some(root.join("worker.toml")),
        working_directory: root.clone(),
        provider_socket: None,
        provider_source: String::new(),
        interactive: platform == Platform::Mac,
        environment: BTreeMap::from([
            ("HOME".into(), root.display().to_string()),
            ("PATH".into(), MINIMAL_PATH.into()),
            (
                "XDG_CONFIG_HOME".into(),
                root.join("config").display().to_string(),
            ),
            (
                "XDG_RUNTIME_DIR".into(),
                root.join("runtime").display().to_string(),
            ),
        ]),
    };
    set_adapter(
        &mut plan,
        Some(root.join("old.sock")),
        "worker.provider_socket",
    )
    .unwrap();
    (home, paths, plan)
}

fn approve(paths: &Paths, plan: &Plan, setting: &str) {
    let config = Path::new(&plan.environment["XDG_CONFIG_HOME"]);
    herdr_registration::register(config);
    let path = azami_config::user_config_path(Some(config), Some(&paths.home)).unwrap();
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(
        path,
        format!(
            "version = 1\n[plugins.{}.worker]\n{setting}\n",
            crate::worker_service_adapter().unwrap().id()
        ),
    )
    .unwrap();
}

pub(super) fn endpoint_fixture(path: &Path) -> tokio::task::JoinHandle<()> {
    let socket = UnixListener::bind(path).unwrap();
    tokio::spawn(async move {
        loop {
            let (stream, _) = socket.accept().await.unwrap();
            let mut stream = BufReader::new(stream);
            let mut line = String::new();
            stream.read_line(&mut line).await.unwrap();
            let request: Value = serde_json::from_str(&line).unwrap();
            let result = match request["method"].as_str() {
                Some("events.subscribe") => json!({"type": "subscription_started"}),
                Some("session.snapshot") => {
                    json!({"type": "session_snapshot", "snapshot": {"panes": []}})
                }
                method => panic!("unexpected method: {method:?}"),
            };
            let response = json!({"id": request["id"], "result": result});
            stream
                .get_mut()
                .write_all(format!("{response}\n").as_bytes())
                .await
                .unwrap();
            if request["method"] == "events.subscribe" {
                // Keep the subscription open alongside the snapshot request.
                tokio::spawn(async move {
                    let _ = stream.read_u8().await;
                });
            }
        }
    })
}

#[tokio::test]
async fn unreadable_terminal_registry_does_not_plan_adapter_removal() {
    let (_home, paths, plan) = fixture(Platform::Mac);
    approve(&paths, &plan, "enabled = true");
    let config = Path::new(&plan.environment["XDG_CONFIG_HOME"]);
    let registry = config.join("herdr/plugins.json");
    assert!(plan.provider_socket.is_some());
    assert_eq!(
        desired_plan(&paths, &plan).unwrap().provider_socket,
        plan.provider_socket
    );

    // A truncated registry is not evidence that Herdr removed the registration.
    fs::write(&registry, b"[").unwrap();
    assert!(matches!(
        desired_plan(&paths, &plan),
        Err(Error::AdapterRegistrationUnverified)
    ));
    let _lock = lock(&paths).unwrap();
    prepare_files(&paths, &plan).unwrap();
    let definition = fs::read(&paths.plist).unwrap();
    let manifest = fs::read(paths.manifest()).unwrap();
    let manager = FakeManager {
        paths: &paths,
        job: RefCell::new(None),
        actions: RefCell::new(Vec::new()),
        fail_bootstrap: Cell::new(false),
        needs_reload: Cell::new(false),
    };
    assert!(matches!(
        restart_with_approved_adapter(&paths, &manager).await,
        Err(Error::AdapterRegistrationUnverified)
    ));
    assert!(manager.actions.borrow().is_empty());
    assert_eq!(fs::read(&paths.plist).unwrap(), definition);
    assert_eq!(fs::read(paths.manifest()).unwrap(), manifest);

    fs::write(
        &registry,
        br#"[{"plugin_id":"azami","manifest_path":"herdr-plugin.toml","enabled":false}]"#,
    )
    .unwrap();
    assert!(
        desired_plan(&paths, &plan)
            .unwrap()
            .provider_socket
            .is_none()
    );

    fs::remove_file(registry).unwrap();
    assert!(
        desired_plan(&paths, &plan)
            .unwrap()
            .provider_socket
            .is_none()
    );
}

#[tokio::test]
async fn a_saved_endpoint_without_plugin_registration_is_never_contacted() {
    for (platform, repair) in [
        (Platform::Linux, false),
        (Platform::Linux, true),
        (Platform::Mac, false),
        (Platform::Mac, true),
    ] {
        let (_home, paths, plan) = fixture(platform);
        let config = Path::new(&plan.environment["XDG_CONFIG_HOME"]);
        approve(&paths, &plan, "enabled = true");
        let registry = config.join("herdr/plugins.json");
        if registry.exists() {
            fs::remove_file(&registry).unwrap();
        }
        let endpoint = plan.provider_socket.as_deref().unwrap();
        let listener = std::os::unix::net::UnixListener::bind(endpoint).unwrap();
        listener.set_nonblocking(true).unwrap();
        let no_connection = || {
            assert_eq!(
                listener.accept().unwrap_err().kind(),
                std::io::ErrorKind::WouldBlock
            );
        };
        let local = service_config(&paths, Some(config)).unwrap();
        assert!(
            resolve_adapter(
                &local,
                Some(endpoint),
                true,
                Some(&paths.home),
                Some(config),
                false
            )
            .unwrap()
            .is_none()
        );
        assert!(
            desired_plan(&paths, &plan)
                .unwrap()
                .provider_socket
                .is_none()
        );
        no_connection();

        {
            let _lock = lock(&paths).unwrap();
            prepare_files(&paths, &plan).unwrap();
        }
        let manager = FakeManager {
            paths: &paths,
            job: RefCell::new(None),
            actions: RefCell::new(Vec::new()),
            fail_bootstrap: Cell::new(false),
            needs_reload: Cell::new(false),
        };
        let report = status(&paths, &manager).await.unwrap();
        no_connection();
        assert_eq!(report.provider_availability, None);
        assert!(report.plan.unwrap().provider_socket.is_none());

        let startup = load_host_plan(
            &paths,
            |name| plan.environment.get(name).map(OsString::from),
            |_| {},
        )
        .unwrap();
        assert!(!startup.environment.contains_key(WORKER_PROVIDER_SOCKET_ENV));
        no_connection();

        let action = if repair {
            fs::remove_file(&paths.plist).unwrap();
            WorkerAction::Install {
                executable: None,
                working_directory: None,
            }
        } else {
            WorkerAction::Restart
        };
        let applied = apply_action(
            &paths,
            &manager,
            None,
            &action,
            None,
            Some(OsStr::new(MINIMAL_PATH)),
        )
        .await
        .unwrap();
        assert!(applied.plan.unwrap().provider_socket.is_none());
        no_connection();
    }
}

async fn reply_status(socket: &UnixListener, endpoint: Option<&Path>) {
    reply_observation(socket, endpoint, true, None).await;
}

async fn reply_observation(
    socket: &UnixListener,
    endpoint: Option<&Path>,
    available: bool,
    image: Option<crate::managed_worker::ImageStamp>,
) {
    let (mut peer, _) = tokio::time::timeout(Duration::from_secs(10), socket.accept())
        .await
        .expect("service did not query the managed Worker")
        .unwrap();
    let size = peer.read_u32().await.unwrap() as usize;
    let mut bytes = vec![0; size];
    peer.read_exact(&mut bytes).await.unwrap();
    let request: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(request["inspect"], true);
    assert_eq!(request["host_pid"], std::process::id());
    let reply = serde_json::to_vec(&json!({
        "delivery_pid": 42,
        "running_fingerprint": "fixture",
        "delivery_ready": true,
        "recovery_pending": false,
        "receipt_intake_fault": false,
        "adapter": {"endpoint": endpoint},
        "adapter_observation": endpoint.map(|endpoint| json!({
            "endpoint": endpoint,
            "available": available,
            "observed_at_unix_ms": 17
        })),
        "delivery_build": "azami fixture",
        "selected_image": image,
    }))
    .unwrap();
    peer.write_u32(reply.len().try_into().unwrap())
        .await
        .unwrap();
    peer.write_all(&reply).await.unwrap();
}

#[tokio::test]
async fn running_status_reuses_observation_and_build_for_the_verified_image() {
    let (_home, paths, plan) = fixture(Platform::Mac);
    let endpoint = plan.provider_socket.as_deref().unwrap();
    let manager = FakeManager {
        paths: &paths,
        job: RefCell::new(None),
        actions: RefCell::new(Vec::new()),
        fail_bootstrap: Cell::new(false),
        needs_reload: Cell::new(false),
    };
    let _lock = lock(&paths).unwrap();
    prepare_files(&paths, &plan).unwrap();
    start(&paths, &manager).await.unwrap();
    approve(&paths, &plan, "enabled = true");
    let provider = std::os::unix::net::UnixListener::bind(endpoint).unwrap();
    provider.set_nonblocking(true).unwrap();
    let receipt = saved_receipt_socket(&plan).unwrap();
    directory(receipt.parent().unwrap(), paths.uid, true).unwrap();
    let control = UnixListener::bind(crate::managed_worker::installer_socket(&receipt)).unwrap();
    let stamp = crate::managed_worker::ImageStamp::read(&plan.executable).unwrap();
    for (observed, available, expected, timestamp) in [
        (Some(endpoint), true, "available", Some(17)),
        (Some(endpoint), false, "unavailable", Some(17)),
        (Some(Path::new("/other")), true, "unknown", None),
        (None, true, "unknown", None),
    ] {
        let (status, ()) = tokio::join!(
            status(&paths, &manager),
            reply_observation(&control, observed, available, Some(stamp))
        );
        let status = status.unwrap();
        assert_eq!(status.provider_availability, Some(expected));
        assert_eq!(status.provider_observed_at_unix_ms, timestamp);
        let mut output = Vec::new();
        render_status(&mut output, &status, false, Language::English).unwrap();
        let output = String::from_utf8(output).unwrap();
        if timestamp.is_some() {
            assert!(output.contains("Last adapter observation: 1970-01-01T00:00:00.017Z"));
        } else {
            assert!(!output.contains("Last adapter observation"));
        }
        assert_eq!(status.delivery_build.as_deref(), Some("azami fixture"));
        assert_eq!(status.selected_build, status.delivery_build);
        assert_eq!(
            provider.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }
}

#[tokio::test]
async fn status_checks_only_an_enabled_endpoint_without_observing_windows() {
    let (_home, paths, plan) = fixture(Platform::Mac);
    let endpoint = plan.provider_socket.as_deref().unwrap();
    let manager = FakeManager {
        paths: &paths,
        job: RefCell::new(None),
        actions: RefCell::new(Vec::new()),
        fail_bootstrap: Cell::new(false),
        needs_reload: Cell::new(false),
    };
    let _lock = lock(&paths).unwrap();
    prepare_files(&paths, &plan).unwrap();
    let socket = std::os::unix::net::UnixListener::bind(endpoint).unwrap();
    socket.set_nonblocking(true).unwrap();
    for disabled in [false, true] {
        if disabled {
            approve(&paths, &plan, "enabled = false");
        }
        let status = status(&paths, &manager).await.unwrap();
        assert_eq!(status.provider_availability, None);
        for json in [false, true] {
            let mut output = Vec::new();
            render_status(&mut output, &status, json, Language::English).unwrap();
            let output = String::from_utf8(output).unwrap();
            assert!(!output.contains(endpoint.to_str().unwrap()));
            assert!(!output.contains("provider_availability"));
        }
        assert_eq!(
            socket.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }

    approve(&paths, &plan, "enabled = true");
    let result = describe_registration(&paths, &manager, RegistrationView::Action)
        .await
        .unwrap();
    assert_eq!(result.provider_availability, Some("unknown"));
    assert_eq!(
        socket.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    let socket = UnixListener::from_std(socket).unwrap();
    let answer = async {
        let (stream, _) = socket.accept().await.unwrap();
        let mut stream = BufReader::new(stream);
        let mut request = String::new();
        stream.read_line(&mut request).await.unwrap();
        let request: Value = serde_json::from_str(&request).unwrap();
        assert_eq!(request["method"], "session.snapshot");
        let reply = json!({
            "id": request["id"],
            "result": {"type": "session_snapshot", "snapshot": {"panes": []}}
        });
        stream
            .write_all(format!("{reply}\n").as_bytes())
            .await
            .unwrap();
    };
    let (result, ()) = tokio::time::timeout(Duration::from_secs(5), async {
        tokio::join!(status(&paths, &manager), answer)
    })
    .await
    .unwrap();
    assert_eq!(result.unwrap().provider_availability, Some("available"));
    drop(socket);
    assert_eq!(
        status(&paths, &manager)
            .await
            .unwrap()
            .provider_availability,
        Some("unavailable")
    );
}

#[tokio::test]
async fn restart_applies_endpoint_and_removal_only_when_the_current_child_confirms() {
    for platform in [Platform::Linux, Platform::Mac] {
        let (_home, paths, mut plan) = fixture(platform);
        // The installed definition can predate the launchd process type.
        plan.interactive = false;
        let old = plan.provider_socket.as_deref().unwrap();
        let new = paths.home.join("new.sock");
        // The documented restart applies the approved socket even when the
        // deployment file still points to the original socket.
        fs::write(
            plan.config.as_ref().unwrap(),
            format!("[worker]\nprovider_socket = {old:?}\n"),
        )
        .unwrap();
        let old_endpoint = endpoint_fixture(old);
        let new_endpoint = endpoint_fixture(&new);
        let manager = FakeManager {
            paths: &paths,
            job: RefCell::new(None),
            actions: RefCell::new(Vec::new()),
            fail_bootstrap: Cell::new(false),
            needs_reload: Cell::new(false),
        };
        {
            let _lock = lock(&paths).unwrap();
            prepare_files(&paths, &plan).unwrap();
            start(&paths, &manager).await.unwrap();
        }
        let receipt = saved_receipt_socket(&plan).unwrap();
        directory(receipt.parent().unwrap(), paths.uid, true).unwrap();
        let socket = UnixListener::bind(crate::managed_worker::installer_socket(&receipt)).unwrap();
        approve(
            &paths,
            &plan,
            &format!("enabled = true\nsocket = {:?}", new.to_str().unwrap()),
        );
        let (pending, ()) =
            tokio::join!(status(&paths, &manager), reply_status(&socket, Some(old)));
        let pending = pending.unwrap();
        assert_eq!(pending.adapter_settings, Some(AdapterSettings::Pending));
        assert_eq!(pending.provider_availability, Some("available"));
        assert_eq!(pending.plan.unwrap(), plan);
        let request = paths.state.join("recovery").join("owned-restart-request");
        assert!(!request.exists());

        manager.actions.borrow_mut().clear();
        let (applied, ()) = tokio::join!(
            apply_action(&paths, &manager, None, &WorkerAction::Restart, None, None),
            reply_status(&socket, Some(&new)),
        );
        let applied = applied.unwrap();
        assert!(!request.exists());
        assert_eq!(applied.adapter_settings, Some(AdapterSettings::Applied));
        let mut expected = plan.clone();
        expected.interactive = platform == Platform::Mac;
        set_adapter(&mut expected, Some(new.clone()), "plugin").unwrap();
        assert_eq!(applied.plan.unwrap(), expected);
        let started = load_host_plan(
            &paths,
            |key| expected.environment.get(key).map(Into::into),
            |_| panic!("the selected adapter must be available to the managed Worker"),
        )
        .unwrap();
        assert_eq!(
            started.environment[WORKER_PROVIDER_SOCKET_ENV],
            new.to_str().unwrap()
        );
        assert_eq!(
            manager.actions.borrow().as_slice(),
            match platform {
                Platform::Linux => &["stop", "daemon-reload", "reset-failed", "start"][..],
                Platform::Mac => &["kill", "bootout", "bootstrap"][..],
            }
        );

        approve(&paths, &plan, "enabled = false");
        let (stale, ()) = tokio::join!(
            apply_action(&paths, &manager, None, &WorkerAction::Restart, None, None),
            reply_status(&socket, Some(&new)),
        );
        let stale = stale.unwrap();
        assert_eq!(stale.adapter_settings, Some(AdapterSettings::Pending));
        assert!(
            paths.adapter_update().exists(),
            "a running manager PID did not confirm the new child setting"
        );
        set_adapter(&mut expected, None, "plugin").unwrap();
        assert_eq!(stale.plan.unwrap(), expected);
        manager.actions.borrow_mut().clear();
        let (waiting, ()) =
            tokio::join!(status(&paths, &manager), reply_status(&socket, Some(&new)));
        assert_eq!(
            waiting.unwrap().adapter_settings,
            Some(AdapterSettings::Pending)
        );
        assert!(paths.adapter_update().exists());
        assert!(manager.actions.borrow().is_empty());
        let (removed, ()) = tokio::join!(
            apply_action(&paths, &manager, None, &WorkerAction::Restart, None, None),
            async {
                reply_status(&socket, None).await;
                reply_status(&socket, None).await;
            },
        );
        let removed = removed.unwrap();
        assert_eq!(removed.adapter_settings, Some(AdapterSettings::Applied));
        assert_eq!(removed.provider_availability, Some("absent"));
        assert!(manager.actions.borrow().is_empty());
        assert!(!paths.adapter_update().exists());

        old_endpoint.abort();
        new_endpoint.abort();
    }
}

#[tokio::test]
async fn unreachable_replacement_preserves_the_running_pending_update() {
    for platform in [Platform::Linux, Platform::Mac] {
        let (_home, paths, plan) = fixture(platform);
        let manager = FakeManager {
            paths: &paths,
            job: RefCell::new(None),
            actions: RefCell::new(Vec::new()),
            fail_bootstrap: Cell::new(false),
            needs_reload: Cell::new(false),
        };
        {
            let _lock = lock(&paths).unwrap();
            prepare_files(&paths, &plan).unwrap();
            start(&paths, &manager).await.unwrap();
        }
        let endpoint = paths.home.join("next.sock");
        let listener = endpoint_fixture(&endpoint);
        approve(
            &paths,
            &plan,
            &format!("enabled = true\nsocket = {endpoint:?}"),
        );
        let pending = apply_action(&paths, &manager, None, &WorkerAction::Restart, None, None)
            .await
            .unwrap();
        assert_eq!(pending.adapter_settings, Some(AdapterSettings::Pending));
        assert_eq!(pending.plan.unwrap().provider_socket, Some(endpoint));
        let pid = manager.job.borrow().as_ref().unwrap().pid.unwrap();
        let definition = fs::read(&paths.plist).unwrap();
        let manifest = fs::read(paths.manifest()).unwrap();
        let update = fs::read(paths.adapter_update()).unwrap();
        manager.actions.borrow_mut().clear();

        let unavailable = paths.home.join("unavailable.sock");
        approve(
            &paths,
            &plan,
            &format!("enabled = true\nsocket = {unavailable:?}"),
        );
        let error = apply_action(&paths, &manager, None, &WorkerAction::Restart, None, None)
            .await
            .err()
            .expect("the replacement endpoint is unavailable");
        assert_eq!(error.report().code, "service_provider_unavailable");
        assert!(manager.actions.borrow().is_empty());
        assert_eq!(manager.job.borrow().as_ref().unwrap().pid, Some(pid));
        assert_eq!(fs::read(&paths.plist).unwrap(), definition);
        assert_eq!(fs::read(paths.manifest()).unwrap(), manifest);
        assert_eq!(fs::read(paths.adapter_update()).unwrap(), update);
        listener.abort();
    }
}

#[tokio::test]
async fn restart_resumes_a_pending_adapter_after_its_endpoint_recovers() {
    for platform in [Platform::Linux, Platform::Mac] {
        let (_home, paths, plan) = fixture(platform);
        let manager = FakeManager {
            paths: &paths,
            job: RefCell::new(None),
            actions: RefCell::new(Vec::new()),
            fail_bootstrap: Cell::new(false),
            needs_reload: Cell::new(false),
        };
        {
            let _lock = lock(&paths).unwrap();
            prepare_files(&paths, &plan).unwrap();
            start(&paths, &manager).await.unwrap();
        }

        let endpoint = paths.home.join("next.sock");
        let listener = endpoint_fixture(&endpoint);
        approve(
            &paths,
            &plan,
            &format!("enabled = true\nsocket = {endpoint:?}"),
        );
        let restart = || apply_action(&paths, &manager, None, &WorkerAction::Restart, None, None);
        let pending = restart().await.unwrap();
        assert_eq!(pending.adapter_settings, Some(AdapterSettings::Pending));
        let next = pending.plan.unwrap();
        let update = fs::read(paths.adapter_update()).unwrap();
        let definition = fs::read(&paths.plist).unwrap();
        let manifest = fs::read(paths.manifest()).unwrap();

        listener.abort();
        assert!(listener.await.unwrap_err().is_cancelled());
        let mut notified = false;
        let started = load_host_plan(
            &paths,
            |key| next.environment.get(key).map(Into::into),
            |_| notified = true,
        )
        .unwrap();
        assert!(!notified);
        assert_eq!(started.environment, next.environment);

        let receipt = saved_receipt_socket(&next).unwrap();
        directory(receipt.parent().unwrap(), paths.uid, true).unwrap();
        let status_socket =
            UnixListener::bind(crate::managed_worker::installer_socket(&receipt)).unwrap();
        let pid = manager.job.borrow().as_ref().unwrap().pid;
        manager.actions.borrow_mut().clear();
        let (unavailable, ()) = tokio::join!(restart(), reply_status(&status_socket, None));
        assert!(manager.actions.borrow().is_empty());
        assert_eq!(manager.job.borrow().as_ref().unwrap().pid, pid);
        assert_eq!(fs::read(&paths.plist).unwrap(), definition);
        assert_eq!(fs::read(paths.manifest()).unwrap(), manifest);
        assert_eq!(fs::read(paths.adapter_update()).unwrap(), update);

        fs::remove_file(&endpoint).unwrap();
        let recovered_endpoint = endpoint_fixture(&endpoint);
        let resumed = tokio::select! {
            result = restart() => result.unwrap(),
            () = async {
                reply_status(&status_socket, None).await;
                reply_status(&status_socket, Some(&endpoint)).await;
                std::future::pending::<()>().await;
            } => unreachable!(),
        };
        assert_eq!(resumed.adapter_settings, Some(AdapterSettings::Applied));
        assert!(matches!(
            unavailable,
            Err(Failure::Service(Error::ProviderUnavailable))
        ));
        assert_eq!(
            manager.actions.borrow().as_slice(),
            match platform {
                Platform::Linux => &["stop", "daemon-reload", "reset-failed", "start"][..],
                Platform::Mac => &["kill", "kickstart"][..],
            }
        );
        assert!(!paths.adapter_update().exists());
        assert_eq!(fs::read(&paths.plist).unwrap(), definition);
        assert_eq!(fs::read(paths.manifest()).unwrap(), manifest);
        recovered_endpoint.abort();
    }
}

#[tokio::test]
async fn restart_recovers_an_interrupted_definition_and_manifest_replacement() {
    for platform in [Platform::Linux, Platform::Mac] {
        let (_home, paths, plan) = fixture(platform);
        let manager = FakeManager {
            paths: &paths,
            job: RefCell::new(None),
            actions: RefCell::new(Vec::new()),
            fail_bootstrap: Cell::new(false),
            needs_reload: Cell::new(false),
        };
        {
            let _lock = lock(&paths).unwrap();
            prepare_files(&paths, &plan).unwrap();
            let previous = owned(&paths, &manager).unwrap().0.unwrap();
            let mut next = previous.clone();
            set_adapter(&mut next.plan, None, "plugin").unwrap();
            let definition = plist(&paths, &next.plan).unwrap();
            next.plist_sha256 = digest(&definition);
            write_record(
                &paths.adapter_update(),
                &AdapterUpdate {
                    previous,
                    next,
                    starting: false,
                },
            )
            .unwrap();
            atomic_write(&paths.plist, &definition).unwrap();
            if platform == Platform::Linux {
                *manager.job.borrow_mut() = Some(Job {
                    path: paths.plist.clone(),
                    arguments: arguments(&paths, &plan).unwrap(),
                    pid: None,
                    state: "stopped".into(),
                });
                manager.needs_reload.set(true);
            }
        }
        approve(&paths, &plan, "enabled = false");
        assert!(matches!(
            systemd::validate_managed_start(&paths),
            Err(Error::AdapterRestartRequired)
        ));
        assert_eq!(
            status(&paths, &manager).await.unwrap().adapter_settings,
            Some(AdapterSettings::Pending)
        );
        assert!(manager.actions.borrow().is_empty());
        let recovered = apply_action(&paths, &manager, None, &WorkerAction::Restart, None, None)
            .await
            .unwrap();
        assert_eq!(recovered.plan.unwrap().provider_socket, None);
        assert_eq!(recovered.adapter_settings, Some(AdapterSettings::Pending));
        assert!(paths.adapter_update().exists());
        assert!(systemd::validate_managed_start(&paths).is_ok());
        assert!(manager.job.borrow().as_ref().unwrap().pid.is_some());
    }
}

#[test]
fn an_invocation_override_does_not_replace_the_approved_service_plan() {
    let (_home, paths, saved) = fixture(Platform::Linux);
    let xdg = Path::new(&saved.environment["XDG_CONFIG_HOME"]);
    let deployment = paths.home.join("deployment.sock");
    let override_path = paths.home.join("override.sock");
    let approved = paths.home.join("approved.sock");
    let resolve = |explicit: &Path, startup_override| {
        let local = azami_cli::LocalConfig::load(Some(xdg), Some(&paths.home)).unwrap();
        resolve_adapter(
            &local,
            Some(explicit),
            startup_override,
            Some(&paths.home),
            Some(xdg),
            false,
        )
        .unwrap()
    };

    assert_eq!(desired_plan(&paths, &saved).unwrap().provider_socket, None);
    assert!(resolve(&deployment, false).is_none());
    assert!(resolve(&override_path, true).is_none());

    approve(
        &paths,
        &saved,
        &format!("enabled = true\nsocket = {:?}", approved.to_str().unwrap()),
    );
    assert_eq!(resolve(&deployment, false).unwrap().path, approved);
    let from_override = resolve(&override_path, true).unwrap();
    assert_eq!(from_override.path, override_path);
    assert_eq!(from_override.source, WORKER_PROVIDER_SOCKET_ENV);
    assert_eq!(
        desired_plan(&paths, &saved).unwrap().provider_socket,
        Some(approved)
    );
    assert_eq!(
        saved.provider_socket.as_deref(),
        Some(paths.home.join("old.sock").as_path())
    );
    approve(&paths, &saved, "enabled = false");
    let local = azami_cli::LocalConfig::load(Some(xdg), Some(&paths.home)).unwrap();
    assert!(
        resolve_adapter(
            &local,
            Some(&deployment),
            false,
            Some(&paths.home),
            Some(xdg),
            false
        )
        .unwrap()
        .is_none()
    );
    assert!(resolve(&override_path, true).is_none());
}

#[tokio::test]
async fn initial_install_can_prepare_and_start_without_a_terminal_adapter() {
    install_adapter_fixture(
        "initial_install_can_prepare_and_start_without_a_terminal_adapter",
        &["absent", "disabled", "skipped"],
    )
    .await;
}

#[tokio::test]
async fn initial_install_ignores_an_unreachable_automatic_endpoint() {
    install_adapter_fixture(
        "initial_install_ignores_an_unreachable_automatic_endpoint",
        &["stale"],
    )
    .await;
}

#[tokio::test]
async fn initial_install_uses_the_approved_socket_from_the_guidance() {
    install_adapter_fixture(
        "initial_install_uses_the_approved_socket_from_the_guidance",
        &["approved"],
    )
    .await;
}

#[tokio::test]
async fn restart_of_a_saved_worker_defers_an_unavailable_adapter() {
    install_adapter_fixture(
        "restart_of_a_saved_worker_defers_an_unavailable_adapter",
        &["unresolved"],
    )
    .await;
}

async fn install_adapter_fixture(test: &str, cases: &[&str]) {
    const CASE: &str = "AZAMI_TEST_ADAPTER_INSTALL_CASE";
    let Ok(case) = std::env::var(CASE) else {
        for case in cases {
            let (_temporary, paths, _) = fixture(Platform::Linux);
            let mut child = Command::new(std::env::current_exe().unwrap());
            child
                .args([
                    "--exact",
                    &format!("worker_service::adapter_tests::{test}"),
                    "--nocapture",
                ])
                .env_clear()
                .env("HOME", &paths.home)
                .env("PATH", MINIMAL_PATH)
                .env("XDG_CONFIG_HOME", paths.home.join("config"))
                .env("XDG_DATA_HOME", paths.home.join("data"))
                .env("XDG_RUNTIME_DIR", paths.home.join("runtime"))
                .env(CASE, case);
            if matches!(*case, "approved" | "disabled") {
                child.env(WORKER_PROVIDER_SOCKET_ENV, paths.home.join("override.sock"));
            }
            let output = child.output().unwrap();
            assert!(
                output.status.success(),
                "{}\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            if !matches!(*case, "approved" | "unresolved") {
                assert!(
                    String::from_utf8_lossy(&output.stderr)
                        .contains("\"provider_verification\":\"absent\"")
                );
            }
        }
        return;
    };
    let paths = Paths::linux(
        std::env::var_os("HOME").unwrap().into(),
        nix::unistd::Uid::effective().as_raw(),
    );
    let fixture_origin = "http://127.0.0.1:30321";
    let config_home = paths.home.join("config");
    let origin_path = crate::worker_origin_path(Some(&config_home), Some(&paths.home)).unwrap();
    azami_config::save_worker_origin(&origin_path, fixture_origin).unwrap();
    fs::write(
        origin_path.with_file_name("config.toml"),
        format!("version = 1\nserver_url = {fixture_origin:?}\n"),
    )
    .unwrap();
    let target =
        azami_config::CredentialTarget::new(fixture_origin, azami_config::CredentialScope::Worker)
            .unwrap();
    azami_config::CredentialStore::from_environment()
        .save_enrollment(&target, Ok("isolated-worker-test-input".into()))
        .unwrap();

    let manager = FakeManager {
        paths: &paths,
        job: RefCell::new(None),
        actions: RefCell::new(Vec::new()),
        fail_bootstrap: Cell::new(false),
        needs_reload: Cell::new(false),
    };
    let install = WorkerAction::Install {
        executable: Some("/bin/sh".into()),
        working_directory: None,
    };
    if case == "approved" {
        let deployment = paths.home.join("worker.toml");
        fs::write(&deployment, "[worker]\nprovider_socket = 'unused.sock'\n").unwrap();
        let endpoint = paths.home.join("approved.sock");
        let listener = endpoint_fixture(&endpoint);
        let config = origin_path.with_file_name("config.toml");
        let source = fs::read_to_string(&config).unwrap();
        fs::write(
            &config,
            format!("{source}\n[plugins.herdr.worker]\nenabled = true\nsocket = {endpoint:?}\n"),
        )
        .unwrap();
        herdr_registration::register(&config_home);
        let installed = apply_action(
            &paths,
            &manager,
            Some(&deployment),
            &install,
            None,
            Some(OsStr::new(MINIMAL_PATH)),
        )
        .await
        .unwrap();
        assert_eq!(installed.plan.unwrap().provider_socket, Some(endpoint));
        listener.abort();
        return;
    }
    if case == "disabled" {
        fs::write(
            origin_path.with_file_name("config.toml"),
            format!("version = 1\nserver_url = {fixture_origin:?}\n[plugins.{}.worker]\nenabled = false\n", crate::worker_service_adapter().unwrap().id()),
        ).unwrap();
    } else if case == "absent" {
        let deployment = paths.home.join("worker.toml");
        fs::write(&deployment, "[worker]\nprovider_socket = 'missing.sock'\n").unwrap();
        let config = origin_path.with_file_name("config.toml");
        let source = fs::read_to_string(&config).unwrap();
        fs::write(
            &config,
            format!("{source}\n[plugins.herdr.worker]\nenabled = true\n"),
        )
        .unwrap();
        herdr_registration::register(&config_home);
        assert!(matches!(
            apply_action(
                &paths,
                &manager,
                Some(&deployment),
                &install,
                None,
                Some(OsStr::new(MINIMAL_PATH))
            )
            .await,
            Err(Failure::Service(Error::ProviderUnavailable))
        ));
        assert!(!paths.manifest().exists());
        assert!(manager.actions.borrow().is_empty());

        fs::write(
            &config,
            format!(
                "{source}\n[plugins.{}.worker]\nenabled = false\n",
                crate::worker_service_adapter().unwrap().id()
            ),
        )
        .unwrap();
        fs::set_permissions(&config, fs::Permissions::from_mode(0o666)).unwrap();
        assert!(matches!(
            apply_action(
                &paths,
                &manager,
                None,
                &install,
                None,
                Some(OsStr::new(MINIMAL_PATH))
            )
            .await,
            Err(Failure::Service(Error::AdapterApprovalUnsafe { .. }))
        ));
        assert!(!paths.plist.exists());
        assert!(!paths.manifest().exists());
        assert!(manager.actions.borrow().is_empty());
        fs::set_permissions(&config, fs::Permissions::from_mode(0o600)).unwrap();
        fs::write(&config, source).unwrap();
    }

    if case == "stale" {
        let socket = config_home.join("herdr/herdr.sock");
        fs::create_dir_all(socket.parent().unwrap()).unwrap();
        drop(UnixListener::bind(&socket).unwrap());
        assert!(socket.exists());
    }
    if case == "unresolved" {
        let config = origin_path.with_file_name("config.toml");
        let source = fs::read_to_string(&config).unwrap();
        let enabled = format!(
            "{source}\n[plugins.{}.worker]\nenabled = true\n",
            crate::worker_service_adapter().unwrap().id()
        );
        fs::write(&config, &enabled).unwrap();
        herdr_registration::register(&config_home);
        let failure = apply_action(
            &paths,
            &manager,
            None,
            &install,
            None,
            Some(OsStr::new(MINIMAL_PATH)),
        )
        .await
        .err()
        .expect("explicit enable without an endpoint must fail");
        let report = failure.report();
        assert_eq!(report.code, "service_provider_unavailable");
        assert_eq!(report.next_commands, ["azami node show"]);
        assert!(!paths.plist.exists());
        assert!(!paths.manifest().exists());
        assert!(manager.actions.borrow().is_empty());

        fs::write(&config, source).unwrap();
        apply_action(
            &paths,
            &manager,
            None,
            &install,
            None,
            Some(OsStr::new(MINIMAL_PATH)),
        )
        .await
        .unwrap();
        let definition = fs::read(&paths.plist).unwrap();
        let manifest = fs::read(paths.manifest()).unwrap();
        let unavailable = paths.home.join("unreachable.sock");
        for desired in [
            enabled.clone(),
            format!("{enabled}socket = {unavailable:?}\n"),
        ] {
            manager.action(&["stop".into()]).unwrap();
            manager.actions.borrow_mut().clear();
            fs::write(&config, desired.as_bytes()).unwrap();
            let status = apply_action(&paths, &manager, None, &WorkerAction::Restart, None, None)
                .await
                .unwrap();
            assert_eq!(status.state, "running");
            assert_eq!(status.adapter_settings, Some(AdapterSettings::Pending));
            assert!(
                manager
                    .actions
                    .borrow()
                    .iter()
                    .any(|action| action == "start")
            );
            assert_eq!(fs::read(&config).unwrap(), desired.as_bytes());
            assert_eq!(fs::read(&paths.plist).unwrap(), definition);
            assert_eq!(fs::read(paths.manifest()).unwrap(), manifest);
        }
        return;
    }

    let listener = if case == "skipped" {
        let socket = config_home.join("herdr/herdr.sock");
        fs::create_dir_all(socket.parent().unwrap()).unwrap();
        let listener = std::os::unix::net::UnixListener::bind(socket).unwrap();
        listener.set_nonblocking(true).unwrap();
        Some(listener)
    } else {
        None
    };
    let installed = apply_action(
        &paths,
        &manager,
        None,
        &install,
        Some((true, Language::English)),
        Some(OsStr::new(MINIMAL_PATH)),
    )
    .await
    .unwrap();
    assert!(installed.installed && installed.loaded);
    assert_eq!(installed.provider_availability, Some("absent"));
    assert_eq!(installed.plan.unwrap().provider_socket, None);
    assert!(systemd::validate_managed_start(&paths).is_ok());
    if let Some(listener) = listener {
        assert_eq!(
            listener.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }
}

#[tokio::test]
async fn restart_lifts_the_launchd_throttle_from_an_installed_worker() {
    let (_home, paths, mut plan) = fixture(Platform::Mac);
    plan.interactive = false;
    set_adapter(&mut plan, None, "plugin").unwrap();
    let manager = FakeManager {
        paths: &paths,
        job: RefCell::new(None),
        actions: RefCell::new(Vec::new()),
        fail_bootstrap: Cell::new(false),
        needs_reload: Cell::new(false),
    };
    {
        let _lock = lock(&paths).unwrap();
        prepare_files(&paths, &plan).unwrap();
        start(&paths, &manager).await.unwrap();
    }
    let interactive = "<key>ProcessType</key><string>Interactive</string>";
    let installed = fs::read_to_string(&paths.plist).unwrap();
    assert!(!installed.contains(interactive));
    // The replacement build accepts the installed definition until a restart.
    assert!(systemd::validate_managed_start(&paths).is_ok());
    assert!(desired_plan(&paths, &plan).is_ok_and(|desired| desired == plan));

    for _ in 0..2 {
        apply_action(&paths, &manager, None, &WorkerAction::Restart, None, None)
            .await
            .unwrap();
        let replaced = fs::read_to_string(&paths.plist).unwrap();
        assert_eq!(replaced.replace(&format!("{interactive}\n"), ""), installed);
        assert!(replaced.contains(interactive));
    }
    let actions = manager.actions.borrow();
    assert_eq!(
        actions.iter().filter(|action| *action == "bootout").count(),
        1
    );
}

#[tokio::test]
async fn failed_bootstrap_preserves_the_old_definition_and_offers_restart() {
    let (_home, paths, plan) = fixture(Platform::Mac);
    let manager = FakeManager {
        paths: &paths,
        job: RefCell::new(None),
        actions: RefCell::new(Vec::new()),
        fail_bootstrap: Cell::new(false),
        needs_reload: Cell::new(false),
    };
    {
        let _lock = lock(&paths).unwrap();
        prepare_files(&paths, &plan).unwrap();
        start(&paths, &manager).await.unwrap();
    }
    approve(&paths, &plan, "enabled = false");
    manager.fail_bootstrap.set(true);
    let failure = apply_action(&paths, &manager, None, &WorkerAction::Restart, None, None)
        .await
        .err()
        .unwrap();
    assert_eq!(failure.report().next_commands, ["azami worker restart"]);
    let update = read_update(&paths).unwrap().unwrap();
    assert_eq!(update.previous.plan, plan);
    assert_eq!(
        update.previous.plist_sha256,
        digest(&plist(&paths, &plan).unwrap())
    );
    manager.fail_bootstrap.set(false);
    let restarted = apply_action(&paths, &manager, None, &WorkerAction::Restart, None, None)
        .await
        .unwrap();
    assert_eq!(restarted.plan.unwrap().provider_socket, None);
    assert!(paths.adapter_update().exists());
}

#[tokio::test]
async fn login_accepts_a_verified_definition_with_a_pending_adapter_removal() {
    for platform in [Platform::Linux, Platform::Mac] {
        let (_home, paths, mut plan) = fixture(platform);
        plan.provider_source = "plugin".into();
        approve(&paths, &plan, "enabled = true");
        let listener = endpoint_fixture(plan.provider_socket.as_deref().unwrap());
        let manager = FakeManager {
            paths: &paths,
            job: RefCell::new(None),
            actions: RefCell::new(Vec::new()),
            fail_bootstrap: Cell::new(false),
            needs_reload: Cell::new(false),
        };
        {
            let _lock = lock(&paths).unwrap();
            prepare_files(&paths, &plan).unwrap();
            start(&paths, &manager).await.unwrap();
        }
        let definition = fs::read(&paths.plist).unwrap();
        let saved = fs::read(paths.manifest()).unwrap();
        let started = load_host_plan(
            &paths,
            |key| plan.environment.get(key).map(Into::into),
            |_| panic!("the saved adapter is available and unchanged"),
        )
        .unwrap();
        assert_eq!(started.environment, plan.environment);
        approve(&paths, &plan, "enabled = false");
        let manifest = systemd::validate_managed_start(&paths).unwrap();
        assert_eq!(manifest.plan, plan);

        let mut notice = None;
        let started = load_host_plan(
            &paths,
            |key| plan.environment.get(key).map(Into::into),
            |key| notice = Some(azami_cli::service_message(Language::English, key)),
        )
        .unwrap();
        assert!(!started.environment.contains_key(WORKER_PROVIDER_SOCKET_ENV));
        assert_eq!(started.environment[ADAPTER_DISABLED], "1");
        assert!(notice.unwrap().contains("azami worker restart"));
        assert_eq!(fs::read(&paths.plist).unwrap(), definition);
        assert_eq!(fs::read(paths.manifest()).unwrap(), saved);
        assert!(matches!(
            load_host_plan(&paths, |_| None, |_| panic!("unverified launch")),
            Err(Error::AdapterRestartRequired)
        ));

        let receipt = saved_receipt_socket(&plan).unwrap();
        directory(receipt.parent().unwrap(), paths.uid, true).unwrap();
        let socket = UnixListener::bind(crate::managed_worker::installer_socket(&receipt)).unwrap();
        let (pending, ()) = tokio::join!(status(&paths, &manager), reply_status(&socket, None));
        let pending = pending.unwrap();
        assert_eq!(pending.adapter_settings, Some(AdapterSettings::Pending));
        assert!(
            pending
                .next_commands
                .iter()
                .any(|cmd| cmd == "azami worker restart")
        );
        listener.abort();
        listener.await.unwrap_err();

        approve(&paths, &plan, "enabled = true");
        let mut notified = false;
        let started = load_host_plan(
            &paths,
            |key| plan.environment.get(key).map(Into::into),
            |_| notified = true,
        )
        .unwrap();
        assert!(!notified);
        assert_eq!(started.environment, plan.environment);
        assert_eq!(fs::read(paths.manifest()).unwrap(), saved);
    }
}

#[tokio::test]
async fn reenable_resolves_relative_socket_from_its_deployment_file() {
    let (_home, paths, mut saved) = fixture(Platform::Linux);
    let deployment = paths.home.join("deployment");
    fs::create_dir(&deployment).unwrap();
    let file = deployment.join("worker.toml");
    fs::write(&file, "[worker]\nprovider_socket = 'same.sock'\n").unwrap();
    saved.config = Some(file);
    set_adapter(&mut saved, None, "plugin").unwrap();
    let expected = deployment.join("same.sock");
    let intended = endpoint_fixture(&expected);
    let wrong = saved.working_directory.join("same.sock");
    let other = endpoint_fixture(&wrong);
    approve(&paths, &saved, "enabled = true");
    let manager = FakeManager {
        paths: &paths,
        job: RefCell::new(None),
        actions: RefCell::new(Vec::new()),
        fail_bootstrap: Cell::new(false),
        needs_reload: Cell::new(false),
    };
    {
        let _lock = lock(&paths).unwrap();
        prepare_files(&paths, &saved).unwrap();
    }
    let restarted = apply_action(&paths, &manager, None, &WorkerAction::Restart, None, None)
        .await
        .unwrap();
    assert_eq!(
        restarted.plan.unwrap().provider_socket.as_ref(),
        Some(&expected)
    );

    let receipt = saved_receipt_socket(&saved).unwrap();
    directory(receipt.parent().unwrap(), paths.uid, true).unwrap();
    let socket = UnixListener::bind(crate::managed_worker::installer_socket(&receipt)).unwrap();
    let (pending, ()) = tokio::join!(
        status(&paths, &manager),
        reply_status(&socket, Some(&wrong))
    );
    assert_eq!(
        pending.unwrap().adapter_settings,
        Some(AdapterSettings::Pending)
    );
    let (applied, ()) = tokio::join!(
        status(&paths, &manager),
        reply_status(&socket, Some(&expected))
    );
    assert_eq!(
        applied.unwrap().adapter_settings,
        Some(AdapterSettings::Applied)
    );
    intended.abort();
    other.abort();
}

#[tokio::test]
async fn writable_approval_target_is_refused_even_behind_a_symlink() {
    let (_home, paths, plan) = fixture(Platform::Mac);
    let manager = FakeManager {
        paths: &paths,
        job: RefCell::new(None),
        actions: RefCell::new(Vec::new()),
        fail_bootstrap: Cell::new(false),
        needs_reload: Cell::new(false),
    };
    {
        let _lock = lock(&paths).unwrap();
        prepare_files(&paths, &plan).unwrap();
        start(&paths, &manager).await.unwrap();
    }
    manager.actions.borrow_mut().clear();
    approve(&paths, &plan, "enabled = false");
    let xdg = Path::new(&plan.environment["XDG_CONFIG_HOME"]);
    let config = azami_config::user_config_path(Some(xdg), Some(&paths.home)).unwrap();
    let target_root = paths.home.join("settings");
    let parent = target_root.join("terminal");
    directory(&parent, paths.uid, false).unwrap();
    let actual = parent.join("real.toml");
    fs::rename(&config, &actual).unwrap();
    std::os::unix::fs::symlink(&actual, &config).unwrap();
    for writable in [&actual, &parent, &target_root, xdg] {
        let initial = fs::metadata(writable).unwrap().permissions();
        fs::set_permissions(writable, fs::Permissions::from_mode(initial.mode() | 0o002)).unwrap();
        let failure = apply_action(&paths, &manager, None, &WorkerAction::Restart, None, None)
            .await
            .err()
            .expect("writable approval must be refused");
        assert_eq!(failure.report().code, "service_adapter_approval_unsafe");
        assert!(manager.actions.borrow().is_empty());
        assert_eq!(owned(&paths, &manager).unwrap().0.unwrap().plan, plan);
        fs::set_permissions(writable, initial).unwrap();
    }
    let applied = apply_action(&paths, &manager, None, &WorkerAction::Restart, None, None)
        .await
        .unwrap();
    assert_eq!(applied.plan.unwrap().provider_socket, None);
}

#[tokio::test]
async fn rollback_unloads_the_stopped_new_launchd_job_before_restoring_the_old_definition() {
    let (_home, paths, mut plan) = fixture(Platform::Mac);
    plan.provider_source = "plugin".into();
    approve(&paths, &plan, "enabled = true");
    let previous_endpoint = endpoint_fixture(plan.provider_socket.as_deref().unwrap());
    let manager = FakeManager {
        paths: &paths,
        job: RefCell::new(None),
        actions: RefCell::new(Vec::new()),
        fail_bootstrap: Cell::new(false),
        needs_reload: Cell::new(false),
    };
    {
        let _lock = lock(&paths).unwrap();
        prepare_files(&paths, &plan).unwrap();
        let previous = owned(&paths, &manager).unwrap().0.unwrap();
        let mut next = previous.clone();
        set_adapter(&mut next.plan, None, "plugin").unwrap();
        let definition = plist(&paths, &next.plan).unwrap();
        next.plist_sha256 = digest(&definition);
        atomic_write(&paths.plist, &definition).unwrap();
        write_record(&paths.manifest(), &next).unwrap();
        *manager.job.borrow_mut() = Some(Job {
            path: paths.plist.clone(),
            arguments: arguments(&paths, &next.plan).unwrap(),
            pid: None,
            state: "stopped".into(),
        });
        write_record(
            &paths.adapter_update(),
            &AdapterUpdate {
                previous,
                next,
                starting: true,
            },
        )
        .unwrap();
    }
    let restored = apply_action(&paths, &manager, None, &WorkerAction::Restart, None, None)
        .await
        .unwrap();
    assert_eq!(restored.plan.unwrap(), plan);
    assert_eq!(
        manager.actions.borrow().as_slice(),
        ["bootout", "bootstrap"]
    );
    assert!(!paths.adapter_update().exists());
    previous_endpoint.abort();
}
