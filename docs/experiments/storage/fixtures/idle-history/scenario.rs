        if let Ok(mode) = std::env::var("AZAMI_IDLE_MODE") {
            let rows = std::env::var("AZAMI_IDLE_ROWS").unwrap().parse::<usize>().unwrap();
            let registrations = std::env::var("AZAMI_IDLE_REGISTRATIONS").unwrap().parse::<usize>().unwrap();
            let database = std::env::var("AZAMI_IDLE_DIRECT_DB").unwrap();
            let fixture_storage = azami_storage::Storage::connect(&database).await.unwrap();
            let mut nodes = vec![enrollment.node_id.clone()];
            let mut peers = vec![worker.clone()];
            for index in 1..=2 {
                let grant = operator.grant_worker_pairing().await.unwrap();
                let enrollment = Client::enroll_worker(&fixture.origin, 4000, grant.pairing_input).await.unwrap();
                nodes.push(enrollment.node_id);
                let peer = Client::new(&fixture.origin, 4000, Credential::Worker(enrollment.credential))
                    .unwrap().with_delivery_offers().connect_input_worker(report(), true).await.unwrap();
                peer.report_observations(1, WorkerObservationReport::Snapshot(Box::new(ObservationSnapshot {
                    panes: vec![ObservedPane {
                        pane_id: format!("fixture-pane-{index}"),
                        session: ObservedSession { session_id: format!("fixture-session-{index}"), ..Default::default() }.into(),
                        ..Default::default()
                    }],
                    ..Default::default()
                }))).await.unwrap();
                peers.push(peer);
            }
            let digest = fixture_storage.seed_idle_history(&azami_formation::RunId(run.into()), &nodes, rows, registrations).await.unwrap();
            drop(fixture_storage);
            eprintln!("IDLE_SEED {mode} {rows} {registrations} {digest}");
            heartbeat.finish().await;
            drop(worker);
            let mut heartbeats = Vec::new();
            let mut subscribers = Vec::new();
            if mode != "server" {
                for peer in &peers {
                    heartbeats.push(FixtureHeartbeat::start(peer));
                    let mut stream = peer.subscribe_deliveries().await.unwrap();
                    subscribers.push(tokio::spawn(async move { stream.receive().await }));
                }
            }
            drop(peers);
            let settings = format!("version = 1
server_url = '{}'
[client]
unary_deadline_ms = 7000
", fixture.origin);
            fixture.directory.write("xdg/azami/config.toml", &settings);
            let mut waiter = if mode == "wait" {
                let mut command = fixture.directory.azami();
                command.env("HERDR_PANE_ID", "lead-pane")
                    .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &socket)
                    .args(["--json", "task", "wait", "task:fixture-quiet", "--team", run, "--timeout", "90"])
                    .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
                Some(tokio::process::Command::from(command).kill_on_drop(true).spawn().unwrap())
            } else { None };
            let relay = std::env::var("AZAMI_IDLE_COUNTER").unwrap();
            let counters = || async {
                let output = tokio::process::Command::new("curl").args(["-fsS", &relay])
                    .output().await.unwrap();
                assert!(output.status.success());
                String::from_utf8(output.stdout).unwrap()
            };
            tokio::time::sleep(Duration::from_secs(4)).await;
            if let Some(child) = &mut waiter { assert!(child.try_wait().unwrap().is_none(), "wait exited before measurement"); }
            let from = counters().await;
            let time = std::time::Instant::now();
            let cpu = azami_storage::idle_probe_cpu(true);
            eprintln!("IDLE_BEGIN {mode} {}", from.trim());
            IDLE_MEASURING.store(true, Ordering::Relaxed);
            tokio::time::sleep(Duration::from_secs(36)).await;
            IDLE_MEASURING.store(false, Ordering::Relaxed);
            let interval = time.elapsed().as_nanos();
            let cpu = azami_storage::idle_probe_cpu(true) - cpu;
            let to = counters().await;
            eprintln!("IDLE_END {mode} {interval} {cpu} {}", to.trim());
            if let Some(child) = &mut waiter {
                assert!(child.try_wait().unwrap().is_none(), "wait exited before the observation window ended");
                child.kill().await.unwrap();
            }
            for thread in &subscribers {
                assert!(!thread.is_finished(), "idle Worker got a Delivery or lost its stream");
            }

            if mode != "server" {
                for _ in 0..10 {
                    for (name, args) in [
                        ("show", vec!["team", "show", "--team", run]),
                        ("list", vec!["task", "list", "--team", run]),
                    ] {
                        let time = std::time::Instant::now();
                        let mut command = fixture.directory.azami();
                        command.env("HERDR_PANE_ID", "lead-pane")
                            .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &socket)
                            .arg("--json").args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
                        let status = tokio::process::Command::from(command).status().await.unwrap();
                        eprintln!("IDLE_FOREGROUND {mode} {name} {} {}", time.elapsed().as_nanos(), status.code().unwrap_or(-1));
                    }
                }
            }
            for thread in subscribers { thread.abort(); }
            for beat in heartbeats { beat.finish().await; }
            server.abort();
            assert!(server.await.unwrap_err().is_cancelled());
            return;
        }
