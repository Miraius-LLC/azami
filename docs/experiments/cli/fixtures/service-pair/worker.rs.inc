        if let Some(base) = std::env::var_os("AZAMI_PAIR_BASE") {
            use sha2::Digest as _;
            use std::os::unix::fs::DirBuilderExt as _;

            const LABEL: &str = "org.azami.test.service-pair";
            let target = format!("gui/{}/{LABEL}", nix::unistd::Uid::effective().as_raw());
            let inspect = || std::process::Command::new("/bin/launchctl")
                .args(["print", &target]).output().unwrap().status.success();
            assert!(!inspect(), "fixture service label already loaded");
            let _cleanup = core::mem::DropGuard::new((), |_| {
                let _ = std::process::Command::new("/bin/launchctl")
                    .args(["bootout", &target]).output();
            });
            let candidate = std::env::var_os("AZAMI_PAIR_CANDIDATE").unwrap();
            let rounds = std::env::var("AZAMI_PAIR_ROUNDS").unwrap().parse::<u32>().unwrap();
            let aa = std::env::var_os("AZAMI_PAIR_AA").is_some();
            let stop_cases = std::env::var_os("AZAMI_PAIR_WORKER_STOP").is_some();
            for pair in 0..=rounds {
                let arms = if pair % 2 == 0 { ["base", "candidate"] } else { ["candidate", "base"] };
                for arm in arms {
                    let binary = if aa || arm == "base" { &base } else { &candidate };
                    let temp = tempfile::tempdir_in("/tmp").unwrap();
                    let home = temp.path().canonicalize().unwrap();
                    std::fs::DirBuilder::new().mode(0o700).create(home.join("run")).unwrap();
                    let bearer = format!("service-pair-synthetic-credential-{pair}-{arm}");
                    let digest: [u8; 32] = sha2::Sha256::digest(&bearer).into();
                    let node = format!("node:{}", hex::encode(digest));
                    let storage = azami_storage::Storage::connect(&fixture.database_url).await.unwrap();
                    azami_storage::test_fixtures::seed_enrolled_worker(
                        &storage, &node, &fixture.origin, &digest,
                    ).await.unwrap();
                    let credential = azami_config::CredentialTarget::new(
                        &fixture.origin, azami_config::CredentialScope::Worker,
                    ).unwrap();
                    let store = azami_config::CredentialStore::new(
                        Some(home.join("data/azami/credentials")), azami_config::OsKeyring,
                    );
                    store.save_enrollment(&credential, Ok(bearer.clone().into())).unwrap();
                    let load = || {
                        let output = std::process::Command::new("/usr/bin/uptime").output().unwrap();
                        String::from_utf8_lossy(&output.stdout).split_once("load averages:")
                            .unwrap().1.trim().to_owned()
                    };
                    let run = async |args: &[&str]| {
                        let mut command = tokio::process::Command::new(binary);
                        command.env_clear().env("HOME", &home)
                            .env("XDG_CONFIG_HOME", home.join("config"))
                            .env("XDG_DATA_HOME", home.join("data"))
                            .env("XDG_RUNTIME_DIR", home.join("run"))
                            .env("PATH", "/usr/bin:/bin").current_dir(&home)
                            .args(["--lang", "en", "--json"]).args(args)
                            .kill_on_drop(true).stdin(Stdio::null());
                        let start = std::time::Instant::now();
                        let output = tokio::time::timeout(Duration::from_secs(40), command.output())
                            .await.unwrap().unwrap();
                        (output, start.elapsed())
                    };
                    let sample = async |name: &str, args: &[&str]| {
                        let before = load();
                        let (output, elapsed) = run(args).await;
                        let after = load();
                        let code = output.status.code().unwrap_or(-1);
                        println!("sample\t{name}\t{pair}\t{arm}\t{code}\t{}\t{before}\t{after}",
                            elapsed.as_nanos());
                        for line in String::from_utf8_lossy(&output.stderr).lines() {
                            if let Some(phase) = line.strip_prefix("manager_phase\t") {
                                println!("phase\t{name}\t{pair}\t{arm}\t{phase}");
                            }
                        }
                        assert_eq!(code, 0, "{name}: {output:?}");
                        serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap()
                    };
                    let ready = async || {
                        timeout(Duration::from_secs(10), async {
                            let mut interval = tokio::time::interval(Duration::from_millis(50));
                            loop {
                                interval.tick().await;
                                let (output, _) = run(&["node", "show"]).await;
                                let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap_or_default();
                                if output.status.success() && json["result"]["managed"]["delivery_ready"] == true {
                                    return json["result"]["pid"].as_u64().expect("fixture Worker PID");
                                }
                            }
                        }).await.expect("fixture Worker did not become ready")
                    };
                    sample("node-add-registered", &["node", "add", &fixture.origin]).await;
                    assert!(inspect());
                    let old = ready().await;
                    sample("node-add-current", &["node", "add", &fixture.origin]).await;
                    assert_eq!(ready().await, old);
                    tokio::time::sleep(Duration::from_secs(11)).await;
                    sample("worker-restart", &["worker", "restart"]).await;
                    assert_ne!(ready().await, old);
                    if stop_cases {
                        sample("node-delete", &["node", "delete"]).await;
                        assert!(!inspect(), "deleted fixture Worker remained loaded");
                        store.save_enrollment(&credential, Ok(bearer.into())).unwrap();
                        let (installed, _) = run(&["node", "add", &fixture.origin]).await;
                        assert!(installed.status.success(), "{installed:?}");
                        ready().await;
                        let stopped = sample("worker-stop", &["worker", "stop"]).await;
                        assert_eq!(stopped["result"]["state"], "stopped");
                        assert!(stopped["result"]["pid"].is_null());
                        assert!(inspect(), "stopped fixture Worker was unloaded");
                    }
                    let (removed, _) = run(&["node", "delete"]).await;
                    assert!(removed.status.success(), "{removed:?}");
                    assert!(!inspect(), "fixture Worker remained loaded");
                    store.forget_worker(&fixture.origin).unwrap();
                }
            }
            heartbeat.finish().await;
            herdr.abort();
            server.abort();
            assert!(server.await.unwrap_err().is_cancelled());
            return;
        }
