#[tokio::test]
async fn latency_fixture_enrollment_administration() {
    let backend = std::env::var("AZAMI_LATENCY_TLS_BACKEND").unwrap();
    let rounds: usize = std::env::var("AZAMI_LATENCY_ROUNDS")
        .unwrap()
        .parse()
        .unwrap();
    let ca = FixtureCa::new();
    let fixture_cli = std::env::var_os("AZAMI_LATENCY_CLI").unwrap();
    for round in 0..=rounds {
        let database = if backend == "postgres" {
            Some(azami_storage::PostgresDatabase::create().await.unwrap())
        } else {
            assert_eq!(backend, "sqlite");
            None
        };
        let scratch = tempfile::tempdir_in("/tmp").unwrap();
        let server = Server::start_with_database(
            &scratch.path().join("server"),
            &ca,
            false,
            database.as_ref().map(azami_storage::PostgresDatabase::url),
        )
        .await;
        let origin = &server.origin;
        let config = server.config.to_str().unwrap();
        let client = CodeEnrollmentClient::new(origin, 4_000)
            .unwrap()
            .with_private_ca(CaCertificates::from_pem(ca.pem.as_bytes()).unwrap())
            .unwrap();
        let invoke = |home: &std::path::Path, round: usize, key: &str, args: &[&str]| {
            let mut command = tokio::process::Command::new(&fixture_cli);
            command
                .env_clear()
                .env("HOME", home)
                .env("XDG_CONFIG_HOME", home.join("config"))
                .env("XDG_DATA_HOME", home.join("data"))
                .env("AZAMI_SERVER_URL", origin)
                .current_dir(home)
                .args(["--lang", "en", "--json"])
                .args(args)
                .kill_on_drop(true)
                .stdin(Stdio::null());
            let key = key.to_owned();
            async move {
                let start = std::time::Instant::now();
                let output = command.output().await.unwrap();
                let wall_ns = start.elapsed().as_nanos();
                println!(
                    "{key}\t{round}\t{}\t{wall_ns}",
                    output.status.code().unwrap_or(-1)
                );
                if !output.status.success() {
                    eprintln!("FIXTURE {key} {round}: {output:?}");
                }
                serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap_or_default()
            }
        };
        let home = scratch.path().join(format!("device-{round}"));
        fs::create_dir(&home).unwrap();
        if backend == "postgres" {
            let empty = azami_storage::PostgresDatabase::create().await.unwrap();
            let migration = scratch.path().join("migrate.toml");
            fs::write(
                &migration,
                format!(
                    "listen = '127.0.0.1:7420'\nhealth_port = 7421\ndatabase_url = {:?}\n",
                    empty.url()
                ),
            )
            .unwrap();
            invoke(
                &home,
                round,
                "server-migrate-fresh-postgres",
                &["server", "migrate", "--config", migration.to_str().unwrap()],
            )
            .await;
        }
        let bundle = serde_json::json!({"result":{"origin":origin,"ca_pem":ca.pem}});
        import(&home, &bundle, origin).await;
        let store = CredentialStore::new(Some(home.join("data/azami/credentials")), FileOnly);

        let candidate = format!("latency-operator-bearer-synthetic-fixture-{round}");
        let credential = activate_enrollment(
            &client,
            &server,
            &format!("latency-operator-{round}"),
            &[(EnrollmentScope::Client, &candidate)],
        )
        .await;
        store.save_client(origin, candidate.into()).unwrap();
        invoke(
            &home,
            round,
            "team-list-operator-tls",
            &["team", "list", "--operator"],
        )
        .await;
        let revoked = invoke(
            &home,
            round,
            "operator-revoke-self",
            &["operator", "revoke-self"],
        )
        .await;
        if let Some(id) = revoked["result"]["credential_id"].as_str() {
            invoke(
                &home,
                round,
                "admin-client-status",
                &[
                    "server",
                    "admin",
                    "client-status",
                    origin,
                    id,
                    "--config",
                    config,
                ],
            )
            .await;
        }
        assert_eq!(credential.effects.len(), 1);

        let candidate = format!("latency-admin-client-bearer-synthetic-fixture-{round}");
        let sqlite_url = format!(
            "sqlite://{}/server/ledger.db?mode=rwc",
            scratch.path().display()
        );
        let url = database
            .as_ref()
            .map_or(sqlite_url.as_str(), azami_storage::PostgresDatabase::url);
        let store = azami_storage::Storage::connect(url).await.unwrap();
        let digest = Sha256::digest(candidate).into();
        let id = format!("client:{}", hex::encode(digest));
        azami_storage::test_fixtures::seed_enrolled_client(&store, &id, origin, &digest)
            .await
            .unwrap();
        drop(store);
        invoke(
            &home,
            round,
            "admin-revoke-client",
            &["server", "admin", "revoke-client", &id, "--config", config],
        )
        .await;

        let candidate = format!("latency-admin-worker-bearer-synthetic-fixture-{round}");
        let worker = activate_enrollment(
            &client,
            &server,
            &format!("latency-admin-worker-{round}"),
            &[(EnrollmentScope::Worker, &candidate)],
        )
        .await;
        let node = worker.effects[0].node_id.as_deref().unwrap();
        invoke(
            &home,
            round,
            "admin-revoke-worker",
            &["server", "admin", "revoke-worker", node, "--config", config],
        )
        .await;
        let pending = client
            .start(
                StartCodeEnrollmentRequest {
                    start_id: format!("latency-pending-{round}"),
                    requester_proof: vec![39; 32],
                    candidates: vec![CodeEnrollmentCandidate {
                        scope: EnrollmentScope::Client.into(),
                        bearer_digest: Sha256::digest(format!("latency-pending-bearer-{round}"))
                            .to_vec(),
                        ..Default::default()
                    }],
                    ..Default::default()
                },
                None,
            )
            .await
            .unwrap();
        invoke(
            &home,
            round,
            "admin-cancel",
            &[
                "server",
                "admin",
                "cancel",
                &pending.attempt.attempt_id,
                "--config",
                config,
            ],
        )
        .await;
    }
}

/// The sample ends at the observation. Reaping the fixture child is outside the clock.
async fn latency_until_ready(
    mut command: tokio::process::Command,
    key: &str,
    round: usize,
    mut ready: impl AsyncFnMut() -> bool,
) {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::inherit())
        .kill_on_drop(true);
    let start = std::time::Instant::now();
    let mut child = command.spawn().unwrap();
    let result = timeout(Duration::from_secs(8), async {
        loop {
            assert!(
                child.try_wait().unwrap().is_none(),
                "{key} exited before readiness"
            );
            if ready().await {
                break;
            }
            tokio::time::sleep(Duration::from_millis(15)).await;
        }
    })
    .await;
    let elapsed = start.elapsed().as_nanos();
    child.kill().await.unwrap();
    result.expect("fixture readiness");
    println!("{key}\t{round}\t0\t{elapsed}");
}

#[tokio::test]
async fn latency_fixture_service_readiness() {
    let backend = std::env::var("AZAMI_LATENCY_TLS_BACKEND").unwrap();
    let rounds: usize = std::env::var("AZAMI_LATENCY_ROUNDS")
        .unwrap()
        .parse()
        .unwrap();
    let executable = std::env::var_os("AZAMI_LATENCY_CLI").unwrap();
    let ca = FixtureCa::new();
    for round in 0..=rounds {
        let database = if backend == "postgres" {
            Some(azami_storage::PostgresDatabase::create().await.unwrap())
        } else {
            assert_eq!(backend, "sqlite");
            None
        };
        let scratch = tempfile::tempdir_in("/tmp").unwrap();
        let path = scratch.path();
        let home = path.join("worker");
        fs::create_dir(&home).unwrap();
        let runtime = path.join("runtime");
        fs::create_dir(&runtime).unwrap();
        fs::set_permissions(&runtime, fs::Permissions::from_mode(0o700)).unwrap();
        let sqlite_url = format!("sqlite://{}/server/ledger.db?mode=rwc", path.display());
        let url = database
            .as_ref()
            .map_or(sqlite_url.as_str(), azami_storage::PostgresDatabase::url);
        let fixture_server =
            Server::start_with_database(&path.join("server"), &ca, false, Some(url)).await;
        let origin = &fixture_server.origin;
        let bundle = serde_json::json!({"result":{"origin":origin,"ca_pem":ca.pem}});
        import(&home, &bundle, origin).await;
        let enrolled = super::super::super::enrolled_worker::seed(url, origin).await;
        let worker = CredentialTarget::new(origin, CredentialScope::Worker).unwrap();
        let store = CredentialStore::new(Some(home.join("data/azami/credentials")), FileOnly);
        store
            .save_enrollment(&worker, Ok(enrolled.credential))
            .unwrap();
        azami_config::save_worker_origin(&home.join("config/azami/worker-origin"), origin).unwrap();
        let command = || {
            let mut command = tokio::process::Command::new(&executable);
            command
                .env_clear()
                .env("HOME", &home)
                .env("XDG_CONFIG_HOME", home.join("config"))
                .env("XDG_DATA_HOME", home.join("data"))
                .env("XDG_RUNTIME_DIR", &runtime)
                .current_dir(&home);
            command
        };
        let mut worker = command();
        worker.args(["--lang", "en", "worker", "start"]);
        let receipts = home.join("data/azami/hook-receipts");
        latency_until_ready(worker, "worker-start-to-node", round, async || {
            fs::read_dir(&receipts).is_ok_and(|entries| {
                entries.flatten().any(|entry| {
                    fs::read_to_string(entry.path().join("node-id"))
                        .is_ok_and(|node| node == enrolled.node_id)
                })
            })
        })
        .await;
        drop(fixture_server);

        let listeners = crate::support::ServerListeners::reserve();
        let settings = path.join("server-cli.toml");
        fs::write(
            &settings,
            format!(
                "listen = {:?}\nhealth_port = {}\ndatabase_url = {:?}\n",
                listeners.api_address().to_string(),
                listeners.health_address().port(),
                url
            ),
        )
        .unwrap();
        let config = azami_server::Config::load(Some(&settings), None, None).unwrap();
        drop(listeners);
        let mut server = command();
        server
            .args(["--lang", "en", "server", "start", "--config"])
            .arg(&settings);
        latency_until_ready(server, "server-start-to-ready", round, async || {
            matches!(
                azami_server::check_ready(&config).await,
                Ok(azami_server::ReadinessStatus::Ready)
            )
        })
        .await;
    }
}
