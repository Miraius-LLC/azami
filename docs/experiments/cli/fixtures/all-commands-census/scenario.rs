        if let Ok(cohort) = std::env::var("AZAMI_CENSUS_COHORT") {
            use secrecy::ExposeSecret as _;
            let rows = std::env::var("AZAMI_IDLE_ROWS").unwrap().parse::<usize>().unwrap();
            let direct = std::env::var("AZAMI_IDLE_DIRECT_DB").unwrap();
            let storage = azami_storage::Storage::connect(&direct).await.unwrap();
            let mut nodes = vec![enrollment.node_id.clone()];
            let mut peers = vec![worker.clone()];
            for index in 1..=2 {
                let pairing = operator.grant_worker_pairing().await.unwrap();
                let enrollment = Client::enroll_worker(&fixture.origin, 4000, pairing.pairing_input).await.unwrap();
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
            let digest = storage.seed_idle_history(&azami_formation::RunId(run.into()), &nodes, rows, 24).await.unwrap();
            println!("SEED {cohort} {rows} 24 {digest}");
            drop(storage);
            let mut beats = Vec::new();
            let mut subscribers = Vec::new();
            for peer in &peers {
                beats.push(FixtureHeartbeat::start(peer));
                let mut stream = peer.subscribe_deliveries().await.unwrap();
                subscribers.push(tokio::spawn(async move {
                    while let Ok(Some(_)) = stream.receive().await {}
                }));
            }

            fixture.directory.write("xdg/azami/config.toml", &format!(
                "version = 1\nserver_url = '{}'\n[client]\nunary_deadline_ms = 7000\n", fixture.origin
            ));
            fixture.directory.write("census-aux.toml", "version = 1\nid = 'aux'\ncoordinator = 'owner'\n[[roles]]\nid = 'owner'\n");
            let sample = |round: usize, key: &str, pane: &str, args: Vec<String>, body: Option<&str>, clean_worker: bool| {
                let id = format!("{round}:{key}");
                let measured = !key.starts_with("setup-");
                let mut child = fixture.directory.azami();
                child.env(azami_config::CLIENT_TOKEN_ENV, OPERATOR)
                    .env("HERDR_PANE_ID", pane)
                    .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &socket)
                    .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
                let terminal = key == "worker-pairing";
                if !terminal && args != ["--version"] { child.arg("--json"); }
                if measured {
                    child.env("AZAMI_CENSUS_SAMPLE", &id).env("AZAMI_READ_PROBE", "1");
                }
                if clean_worker {
                    let isolation = fixture.directory.0.join(format!("join-{round}"));
                    let data = isolation.join("data");
                    let config = isolation.join("config");
                    std::fs::create_dir_all(&data).unwrap();
                    std::fs::create_dir_all(&config).unwrap();
                    child.env("XDG_DATA_HOME", data).env("XDG_CONFIG_HOME", config);
                }
                child.args(args);
                let body = body.map(str::as_bytes).map(<[u8]>::to_vec);
                async move {
                    let started = std::time::Instant::now();
                    let result = tokio::task::spawn_blocking(move || {
                        if terminal {
                            let mut tty = super::pairing_terminal::Terminal::new();
                            let mut child = child.stdin(tty.slave.try_clone().unwrap())
                                .stdout(tty.slave.try_clone().unwrap()).spawn().unwrap();
                            tty.wait_hidden(&mut child);
                            tty.send(format!("{OPERATOR}\n").as_bytes());
                            let output = super::pairing_terminal::finish(child);
                            return output;
                        }
                        if body.is_some() { child.stdin(Stdio::piped()); }
                        let mut child = child.spawn().unwrap();
                        if let Some(body) = body {
                            let _ = child.stdin.take().unwrap().write_all(&body);
                        }
                        child.wait_with_output().unwrap()
                    }).await.unwrap();
                    let duration = started.elapsed().as_nanos();
                    let mut connections = 0;
                    let mut rpc = 0;
                    let stderr = String::from_utf8_lossy(&result.stderr);
                    for line in stderr.lines() {
                        if line.starts_with("PROFILE_CONNECTION ") && line.ends_with(" true") { connections += 1; }
                        if let Some(method) = line.strip_prefix("CENSUS_RPC ") {
                            println!("RPC {id} {method}");
                            rpc += 1;
                        }
                    }
                    let code = stderr.lines()
                        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
                        .find_map(|value| value["code"].as_str().map(str::to_owned))
                        .unwrap_or_else(|| "-".into());
                    let value = serde_json::from_slice::<serde_json::Value>(&result.stdout).unwrap_or_default();
                    if measured {
                        println!("SAMPLE {id} {duration} {} {code} {connections} {rpc}", result.status.code().unwrap_or(-1));
                    } else {
                        assert!(result.status.success(), "fixture setup failed for {id}: {code}");
                    }
                    value
                }
            };
            macro_rules! sample {
                ($round:expr, $name:expr, $pane:expr, $args:expr, $body:expr, $clean:expr) => {{
                    let args: Vec<&str> = $args;
                    sample($round, $name, $pane, args.into_iter().map(str::to_owned).collect(), $body, $clean)
                }};
            }
            macro_rules! exec {
                ($round:expr, $name:expr, $args:expr, $body:expr) => {
                    sample!($round, $name, "lead-pane", $args, $body, false)
                };
            }

            tokio::time::sleep(Duration::from_secs(4)).await;
            let msg = exec!(0, "setup-message", vec!["message", "write", "member", "--member", "reviewer", "--team", run], Some("Synthetic text")).await;
            let message = msg["result"]["message_id"].as_str().unwrap();
            let message_command = msg["result"]["command_id"].as_str().unwrap();
            let report_task = "task:fixture-progress";
            let config = fixture.config.to_str().unwrap();
            let total_rounds = std::env::var("AZAMI_CENSUS_ROUNDS").unwrap().parse::<usize>().unwrap();
            for round in 0..=total_rounds {
                let close_key = format!("census-task-close-{round}");
                let cancel_key = format!("census-task-cancel-{round}");
                let create_key = format!("census-task-create-{round}");
                let close_task = format!("task:{close_key}");
                let cancel_task = format!("task:{cancel_key}");
                let aux_key = format!("census-aux-{round}");
                let aux_team = format!("run:{aux_key}");
                let renamed = format!("census-main-{round}");
                let result_key = format!("census-result-{round}");
                let progress_key = format!("census-progress-{round}");
                for key in [&close_key, &cancel_key] {
                    exec!(round, "setup-task", vec!["task", "create", "reviewer", "--team", run,
                         "--summary", "Synthetic Task", "--acceptance", "Produce a result", "--command-id", key], None).await;
                }
                sample!(round, "setup-result", "review-pane", vec!["task", "write", &close_task, "--team", run,
                     "--kind", "result", "--command-id", &result_key], Some("Synthetic result"), false).await;
                let mut cases = vec![
                    ("server-check-ready", "lead-pane", vec!["server", "check-ready", "--config", config], None, false),
                    ("version", "lead-pane", vec!["--version"], None, false),
                    ("team-list", "lead-pane", vec!["team", "list"], None, false),
                    ("team-show", "lead-pane", vec!["team", "show", "--team", run], None, false),
                    ("team-rename", "lead-pane", vec!["team", "rename", run, "--name", &renamed, "--command-id", &renamed], None, false),
                    ("member-list", "lead-pane", vec!["member", "list", "--team", run], None, false),
                    ("member-show", "lead-pane", vec!["member", "show"], None, false),
                    ("pane-list", "lead-pane", vec!["pane", "list"], None, false),
                    ("task-list", "lead-pane", vec!["task", "list", "--team", run], None, false),
                    ("task-read", "lead-pane", vec!["task", "read", &close_task, "--team", run], None, false),
                    ("task-wait", "lead-pane", vec!["task", "wait", &close_task, "--team", run, "--timeout", "10"], None, false),
                    ("task-write", "lead-pane", vec!["task", "write", report_task, "--team", run, "--kind", "progress", "--command-id", &progress_key], Some("Synthetic progress"), false),
                    ("task-create", "lead-pane", vec!["task", "create", "reviewer", "--team", run,
                         "--summary", "Synthetic Task", "--acceptance", "Produce a result", "--command-id", &create_key], None, false),
                    ("task-cancel", "lead-pane", vec!["task", "cancel", &cancel_task, "--team", run, "--reason", "Synthetic cancellation"], None, false),
                    ("message-list", "review-pane", vec!["message", "read", "--team", run], None, false),
                    ("message-read", "review-pane", vec!["message", "read", message, "--team", run], None, false),
                    ("message-status", "lead-pane", vec!["message", "write", "--team", run, "--command-id", message_command], None, false),
                    ("message-write", "lead-pane", vec!["message", "write", "member", "--member", "reviewer", "--team", run], Some("Synthetic text"), false),
                    ("worker-recover", "lead-pane", vec!["worker", "recover", &fixture.origin], None, false),
                ];
                if round % 2 == 0 { cases.reverse(); }
                for (key, pane, args, body, clean_worker) in cases {
                    sample!(round, key, pane, args, body, clean_worker).await;
                }
                exec!(round, "task-close", vec!["task", "close", &close_task, "--team", run], None).await;
                exec!(round, "team-create", vec!["team", "create", &aux_key, "--operator", "--formation", "census-aux.toml",
                    "--seat", "owner=auxiliary@work-d", "--command-id", &aux_key], None).await;
                exec!(round, "team-close", vec!["team", "close", &aux_team, "--operator"], None).await;
                let added = exec!(round, "member-add", vec!["member", "add", "helper-3@work-c", "--team", run], None).await;
                let added_member = added["result"]["added"].as_array()
                    .and_then(|members| members.iter().find(|member| member["role_id"] == "helper-3"))
                    .and_then(|member| member["member_id"].as_str()).map(str::to_owned);
                // Automatic IDs are stable within a seating batch and are resolved through member list.
                let member = if let Some(member) = added_member { member } else {
                    let view = exec!(round, "setup-member-view", vec!["team", "show", "--team", run, "--operator"], None).await;
                    view["result"]["member_overview"]["members"].as_array()
                        .and_then(|members| members.iter().find(|member| member["role_id"] == "helper-3"))
                        .and_then(|member| member["member_id"].as_str()).unwrap_or("missing").to_owned()
                };
                let movement = format!("helper-4={member}");
                exec!(round, "member-move", vec!["member", "move", &movement, "--team", run], None).await;
                exec!(round, "member-delete", vec!["member", "delete", &member, "--team", run], None).await;

                sample!(round, "worker-pairing", "lead-pane", vec!["worker", "pairing", &fixture.origin], None, false).await;
                let pairing = operator.grant_worker_pairing().await.unwrap();
                sample!(round, "worker-join", "lead-pane", vec!["worker", "join", &fixture.origin],
                    Some(pairing.pairing_input.expose_secret()), true).await;
                sample!(round, "worker-revoke", "lead-pane", vec!["worker", "revoke", &fixture.origin, &pairing.node_id],
                    Some(OPERATOR), false).await;
                assert!(subscribers.iter().all(|thread| !thread.is_finished()), "Worker stream disconnected");
            }
            for thread in subscribers { thread.abort(); }
            for beat in beats { beat.finish().await; }
            server.abort();
            assert!(server.await.unwrap_err().is_cancelled());
            return;
        }
