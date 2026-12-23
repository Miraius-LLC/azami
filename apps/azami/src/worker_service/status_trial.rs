//! Paired status measurement against a disposable LaunchAgent and Ledger.

use super::*;
use azami_config::{CredentialScope, CredentialStore, CredentialTarget, OsKeyring};
use serde_json::Value;

const TRIAL_LABEL: &str = "org.azami.test.node-status";

#[tokio::test]
#[ignore = "requires two release binaries built for the disposable LaunchAgent label"]
async fn paired_worker_status_on_an_isolated_launch_agent() {
    let baseline = trial_binary("AZAMI_STATUS_TRIAL_BASELINE");
    let candidate = trial_binary("AZAMI_STATUS_TRIAL_CANDIDATE");
    let temp = tempfile::Builder::new()
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir_in("/tmp")
        .unwrap();
    let home = temp.path().canonicalize().unwrap();
    let paths = Paths::new(
        home.clone(),
        nix::unistd::Uid::effective().as_raw(),
        TRIAL_LABEL.into(),
    );
    let manager = Launchctl;
    assert!(manager.inspect(&paths).unwrap().is_none());
    let _cleanup = core::mem::DropGuard::new(paths.clone(), |paths| {
        let _ = Launchctl.action(&["bootout".into(), paths.target()]);
    });
    let configuration = home.join("server.toml");
    let api = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let health = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = api.local_addr().unwrap();
    let origin = format!("http://{address}");
    let db = format!("sqlite://{}?mode=rwc", home.join("ledger.db").display());
    fs::write(
        &configuration,
        format!(
            "listen = '{address}'\nhealth_port = {}\ndatabase_url = {db:?}\n",
            health.local_addr().unwrap().port()
        ),
    )
    .unwrap();
    let config = azami_server::Config::load(Some(&configuration), None, None).unwrap();
    let storage = azami_storage::Storage::open_ledger(&db, azami_storage::MigrationMode::Explicit)
        .await
        .unwrap();
    let token = hex::encode(Sha256::digest(origin.as_bytes()));
    let digest = Sha256::digest(token.as_bytes()).into();
    azami_storage::test_fixtures::seed_enrolled_worker(
        &storage,
        &format!("node:{}", hex::encode(digest)),
        &origin,
        &digest,
    )
    .await
    .unwrap();
    drop(storage);
    let server = tokio::spawn(async move {
        azami_server::serve_with_listeners(config, &azami_core::Hooks::default(), api, health).await
    });
    let _stop_server = core::mem::DropGuard::new(server, |task| task.abort());
    let store = CredentialStore::new(
        azami_config::credential_directory(None, Some(&home)),
        OsKeyring,
    );
    let target = CredentialTarget::new(&origin, CredentialScope::Worker).unwrap();
    store.save_enrollment(&target, Ok(token.into())).unwrap();
    let _forget = core::mem::DropGuard::new((), |_| {
        store.forget_worker(&origin).unwrap();
    });
    azami_config::save_worker_origin(
        &crate::worker_origin_path(None, Some(&home)).unwrap(),
        &origin,
    )
    .unwrap();
    let approval = approval_path(&paths, None).unwrap();
    let endpoint = home.join("herdr.sock");
    fs::create_dir_all(approval.parent().unwrap()).unwrap();
    fs::write(
        &approval,
        format!("version = 1\n[plugins.herdr.worker]\nenabled = true\nsocket = {endpoint:?}\n"),
    )
    .unwrap();
    let provider = super::adapter_tests::endpoint_fixture(&endpoint);
    let _stop_provider = core::mem::DropGuard::new(provider, |task| task.abort());
    let executable = home.join("azami");
    crate::executable_fixture::copy_executable(&candidate, &executable);
    let mut plan = Plan {
        executable,
        config: None,
        working_directory: home.clone(),
        provider_socket: None,
        provider_source: String::new(),
        environment: BTreeMap::from([
            ("HOME".into(), string(&home).unwrap()),
            (
                "PATH".into(),
                service_path(std::env::var_os("PATH").as_deref()).unwrap(),
            ),
            (
                "XDG_RUNTIME_DIR".into(),
                string(&home.join("runtime")).unwrap(),
            ),
        ]),
    };
    set_adapter(&mut plan, Some(endpoint), "plugin").unwrap();
    let _lock = lock(&paths).unwrap();
    prepare_files(&paths, &plan).unwrap();
    start(&paths, &manager).await.unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    let (pid, expected) = loop {
        let (result, _) = sample(&candidate, &home, ["node", "show"]).await;
        if result["managed"]["delivery_ready"] == true
            && result["provider_availability"] == "available"
        {
            assert_eq!(result["selected_build"], result["delivery_build"]);
            let pid = result["pid"].as_u64().unwrap();
            let numeric_pid = u32::try_from(pid).unwrap();
            let (job, enabled) = manager.running_status(&paths, &plan).await.unwrap();
            assert_eq!((job.pid, enabled), (Some(numeric_pid), true));
            let managed = managed_child_status(&plan, Some(&job))
                .await
                .unwrap()
                .unwrap();
            assert!(managed.selected_image.is_some_and(|stamp| {
                Some(stamp) == crate::managed_worker::ImageStamp::read(&plan.executable)
            }));
            break (pid, comparable(result));
        }
        assert!(
            Instant::now() < deadline,
            "fixture must have a ready Worker and source observation"
        );
    };
    for round in 0..=20 {
        let order = if round % 2 == 0 {
            ["a1", "a2", "b"]
        } else {
            ["b", "a2", "a1"]
        };
        for (index, arm) in order.into_iter().enumerate() {
            let (binary, command) = if arm == "b" {
                (&candidate, ["node", "show"])
            } else {
                (&baseline, ["worker", "status"])
            };
            let (result, duration) = sample(binary, &home, command).await;
            assert_eq!(result["pid"], pid);
            assert_eq!(comparable(result), expected);
            println!(
                "status_sample\t{round}\t{index}\t{arm}\t{}",
                duration.as_nanos()
            );
        }
    }
    let job = manager.inspect(&paths).unwrap().unwrap();
    for round in 1..=20 {
        let started = Instant::now();
        manager.inspect(&paths).unwrap().unwrap();
        phase(round, "launchctl_job", started);
        let started = Instant::now();
        assert_eq!(manager.enabled(&paths).unwrap(), Some(true));
        phase(round, "launchctl_enablement", started);
        let started = Instant::now();
        assert!(manager.running_status(&paths, &plan).await.is_some());
        phase(round, "launchctl_combined", started);
        let started = Instant::now();
        let managed = managed_child_status(&plan, Some(&job))
            .await
            .unwrap()
            .unwrap();
        phase(round, "local_worker", started);
        let started = Instant::now();
        assert!(selected_build(&plan).is_some());
        phase(round, "selected_version", started);
        let started = Instant::now();
        assert!(delivery_build(&paths, job.pid.unwrap(), &managed).is_some());
        phase(round, "delivery_version", started);
        let started = Instant::now();
        let _ = service_codex(&paths, &plan).await;
        phase(round, "codex_capability", started);
        let started = Instant::now();
        let endpoint = plan.provider_socket.as_deref().unwrap();
        assert!(
            crate::worker_service_adapter()
                .unwrap()
                .responds(endpoint)
                .await
        );
        phase(round, "adapter_snapshot", started);
    }
    uninstall(&paths, &manager).await.unwrap();
}

fn phase(round: usize, name: &str, started: Instant) {
    println!(
        "status_phase\t{round}\t{name}\t{}",
        started.elapsed().as_nanos()
    );
}

fn trial_binary(variable: &str) -> PathBuf {
    let path = PathBuf::from(std::env::var_os(variable).expect("supply the release binary"));
    assert!(path.is_absolute());
    path
}

async fn sample(binary: &Path, home: &Path, command: [&str; 2]) -> (Value, Duration) {
    let now = Instant::now();
    let output = tokio::process::Command::new(binary)
        .args(["--lang", "en", "--json"])
        .args(command)
        .env_clear()
        .env("HOME", home)
        .env("PATH", MINIMAL_PATH)
        .output()
        .await
        .unwrap();
    let duration = now.elapsed();
    assert!(output.status.success(), "status must succeed");
    let mut envelope: Value = serde_json::from_slice(&output.stdout).unwrap();
    (envelope["result"].take(), duration)
}

fn comparable(mut status: Value) -> Value {
    status
        .as_object_mut()
        .unwrap()
        .remove("provider_observed_at_unix_ms");
    for key in ["next_commands", "codex_repair_commands"] {
        for command in status[key].as_array_mut().unwrap() {
            match command.as_str() {
                Some("azami worker status") => *command = "azami node show".into(),
                Some("azami worker install") => *command = "azami node add SERVER".into(),
                _ => {}
            }
        }
    }
    status
}
