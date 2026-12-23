{
    if let Some(binary) = std::env::var_os("AZAMI_CUTOVER_SERVICE_CLI") {
        use std::os::unix::fs::DirBuilderExt as _;
        use sha2::Digest as _;
        const LABEL: &str = "org.azami.test.cli-cutover-latency";
        let target = format!("gui/{}/{LABEL}", nix::unistd::Uid::effective().as_raw());
        let inspect = || std::process::Command::new("/bin/launchctl")
            .args(["print", &target]).output().unwrap().status.success();
        assert!(!inspect(), "fixture LaunchAgent label is already in use");
        let _cleanup = core::mem::DropGuard::new((), |_| {
            let _ = std::process::Command::new("/bin/launchctl")
                .args(["bootout", &target]).output();
        });
        let rounds = std::env::var("AZAMI_CUTOVER_ROUNDS").unwrap().parse::<u32>().unwrap();
        let trace_restart = std::env::var_os("AZAMI_CUTOVER_RESTART").is_some();
        println!("case\tindex\texit\tns\tload1\tload5\tload15\treason");
        for round in 0..=rounds {
            let temp = tempfile::tempdir_in("/tmp").unwrap();
            let home = temp.path().canonicalize().unwrap();
            std::fs::DirBuilder::new().mode(0o700).create(home.join("run")).unwrap();
            let bearer = format!("cutover-local-service-credential-fixture-{round}");
            let digest: [u8; 32] = sha2::Sha256::digest(&bearer).into();
            let node = format!("node:{}", hex::encode(digest));
            let storage = azami_storage::Storage::connect(&fixture.database_url).await.unwrap();
            azami_storage::test_fixtures::seed_enrolled_worker(
                &storage, &node, &fixture.origin, &digest,
            ).await.unwrap();
            drop(storage);
            let credential = azami_config::CredentialTarget::new(
                &fixture.origin, azami_config::CredentialScope::Worker,
            ).unwrap();
            let store = azami_config::CredentialStore::new(
                Some(home.join("data/azami/credentials")), azami_config::OsKeyring,
            );
            store.save_enrollment(&credential, Ok(bearer.into())).unwrap();
            let output = async |args: &[&str]| {
                let mut command = tokio::process::Command::new(&binary);
                command.env_clear().env("HOME", &home)
                    .env("XDG_CONFIG_HOME", home.join("config"))
                    .env("XDG_DATA_HOME", home.join("data"))
                    .env("XDG_RUNTIME_DIR", home.join("run"))
                    .env("PATH", "/usr/bin:/bin").current_dir(&home)
                    .args(["--lang", "en", "--json"]).args(args)
                    .kill_on_drop(true).stdin(Stdio::null());
                if trace_restart && args == ["worker", "restart"] {
                    command.env("AZAMI_RESTART_PHASES", "1");
                }
                let start = std::time::Instant::now();
                let result = tokio::time::timeout(Duration::from_secs(32), command.output())
                    .await.unwrap().unwrap();
                let elapsed = start.elapsed();
                let body: serde_json::Value = serde_json::from_slice(
                    if result.status.success() { &result.stdout } else { &result.stderr },
                ).unwrap_or_default();
                (result.status.code().unwrap_or(-1), elapsed, body, result.stderr)
            };
            let sample = async |label: &str, args: &[&str]| {
                let (status, elapsed, body, stderr) = output(args).await;
                for line in String::from_utf8_lossy(&stderr).lines() {
                    if let Some(phase) = line.strip_prefix("restart_phase\t") {
                        println!("phase\t{label}\t{round}\t{phase}");
                    }
                }
                println!("{label}\t{round}\t{status}\t{}\t\t\t\t{}",
                    elapsed.as_nanos(), body["code"].as_str().unwrap_or(""));
                assert_eq!(status, 0, "{label}: {:?}", body["code"]);
            };
            let ready = async || {
                let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
                let mut interval = tokio::time::interval(Duration::from_millis(50));
                tokio::time::timeout_at(deadline, async {
                    loop {
                        interval.tick().await;
                        let (status, _, body, _) = output(&["node", "show"]).await;
                        if status == 0 && body["result"]["managed"]["delivery_ready"] == true {
                            break body["result"]["pid"].as_u64().expect("fixture Worker PID");
                        }
                    }
                }).await.expect("disposable service did not become ready")
            };
            let origin = &fixture.origin;
            sample("node-add-registered", &["node", "add", origin]).await;
            assert!(inspect(), "fixture LaunchAgent was not loaded");
            let original_pid = ready().await;
            sample("node-add-current", &["node", "add", origin]).await;
            let aged_at = tokio::time::Instant::now() + Duration::from_secs(11);
            tokio::time::sleep_until(aged_at).await;
            if trace_restart {
                sample("worker-restart-aged", &["worker", "restart"]).await;
                let new_ready = std::time::Instant::now();
                let aged_pid = ready().await;
                assert_ne!(aged_pid, original_pid);
                assert!(new_ready.elapsed() < Duration::from_secs(2));
                sample("worker-restart-rapid", &["worker", "restart"]).await;
                assert_ne!(ready().await, aged_pid);
            } else {
                sample("worker-restart", &["worker", "restart"]).await;
                assert_ne!(ready().await, original_pid);
            }
            sample("worker-stop", &["worker", "stop"]).await;
            sample("node-delete-stopped", &["node", "delete"]).await;
            assert!(!inspect(), "fixture LaunchAgent remained loaded after deletion");
            store.forget_worker(origin).unwrap();
        }
        heartbeat.finish().await;
        herdr.abort();
        server.abort();
        assert!(server.await.unwrap_err().is_cancelled());
        return;
    }
}
