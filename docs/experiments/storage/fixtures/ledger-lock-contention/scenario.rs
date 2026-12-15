        if std::env::var_os("AZAMI_WRITER_PROBE").is_some() {
            fixture.directory.write(
                "xdg/azami/config.toml",
                &format!("version = 1\nserver_url = '{}'\n[client]\nunary_deadline_ms = 10000\n", fixture.origin),
            );
            let actors = [
                ("lead-pane", "leader"), ("review-pane", "reviewer"),
                ("work-a-pane", "load-a"), ("work-b-pane", "load-b"),
                ("work-c-pane", "load-c"), ("work-d-pane", "load-d"),
                ("work-e-pane", "load-e"), ("work-f-pane", "load-f"),
            ];
            let parse = |output: std::process::Output| {
                assert!(output.status.success(), "{output:?}");
                serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap()
            };
            let mut assignments = Vec::new();
            let mut message_commands = Vec::new();
            for (index, &(pane, member)) in actors.iter().enumerate() {
                let id = format!("lock-probe-assignment-{index}");
                let result = parse(invoke("lead-pane", &["task", "create", "--command-id", &id,
                    "--team", run, "--member", member, "--summary", "Synthetic active Task",
                    "--acceptance", "Return the fixture report"], None).await.unwrap());
                assert_eq!(result["result"]["task_id"], format!("task:{id}"));
                assignments.push((azami_formation::TaskId(format!("task:{id}")), azami_formation::MemberId(member.into())));
                let recipient = if index == 0 { "reviewer" } else { "leader" };
                let message = parse(invoke(pane, &["message", "write", "member", "--team", run, "--member", recipient],
                    Some("Synthetic Message for lookup")).await.unwrap());
                message_commands.push(message["result"]["command_id"].as_str().unwrap().to_owned());
            }

            let inventory = azami_storage::Storage::connect(&fixture.database_url).await.unwrap();
            let (count, digest) = inventory.seed_writer_probe_history(
                &azami_formation::RunId(run.into()), &assignments,
            ).await.unwrap();
            eprintln!("LOCK_SEED {count} {digest}");
            assert_eq!(count, 10_000);
            drop(inventory);
            let issue = |phase: &str, wave: usize, actor: usize| {
                let (pane, _) = actors[actor];
                let (op, args, body) = match (wave + actor) % 4 {
                    0 => ("send", vec!["message", "write", "member", "--team", run, "--member",
                        if actor == 0 { "reviewer" } else { "leader" }], Some("Synthetic mixed workload Message")),
                    1 => ("progress", vec!["task", "write", &assignments[actor].0.0, "--team", run,
                        "--kind", "progress"], Some("Synthetic mixed workload Progress")),
                    2 => ("lookup", vec!["message", "write", "--team", run, "--command-id",
                        &message_commands[actor]], None),
                    _ => ("show", vec!["team", "show", "--team", run], None),
                };
                let label = format!("{phase}:{op}:{wave}:{actor}");
                let now = std::time::Instant::now();
                let expected_message = message_commands[actor].clone();
                let expected_task = assignments[actor].0.0.clone();
                let mut command = fixture.directory.azami();
                command.env("HERDR_PANE_ID", pane)
                    .env("AZAMI_LOCK_PROBE_COMMAND", &label)
                    .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &socket)
                    .arg("--json").args(args).stdout(Stdio::piped()).stderr(Stdio::piped());
                let result = tokio::task::spawn_blocking(move || {
                    if let Some(body) = body {
                        let mut child = command.stdin(Stdio::piped()).spawn().unwrap();
                        child.stdin.take().unwrap().write_all(body.as_bytes()).unwrap();
                        child.wait_with_output().unwrap()
                    } else { command.output().unwrap() }
                });
                async move {
                    let output = result.await.unwrap();
                    let value: serde_json::Value = serde_json::from_slice(
                        if output.status.success() { &output.stdout } else { &output.stderr }
                    ).unwrap_or_default();
                    let payload = &value["result"];
                    let verified = match op {
                        "send" => payload["message_id"].is_string(),
                        "lookup" => payload["command_id"] == expected_message && payload["message_id"].is_string(),
                        "progress" => payload["report_id"].is_string() &&
                            payload.get("task_id").is_none_or(|scope| scope == expected_task.as_str()),
                        "show" => value.to_string().contains(run),
                        _ => false,
                    };
                    eprintln!("LOCK_COMMAND {label} {} {} {} {}", output.status.code().unwrap_or(-1),
                        now.elapsed().as_nanos(), verified,
                        value["code"].as_str().unwrap_or("ok"));
                    output.status.success() && verified
                }
            };
            let mut failures = 0;
            for actor in 0..actors.len() {
                if !issue("warm", 0, actor).await { failures += 1; }
            }
            WRITER_PROBE_ENABLED.store(true, Ordering::Relaxed);
            for actor in 0..actors.len() {
                if !issue("serial", 0, actor).await { failures += 1; }
            }
            for wave in 0..8 {
                let mut commands = tokio::task::JoinSet::new();
                for actor in 0..actors.len() {
                    commands.spawn(issue("mixed", wave, actor));
                }
                while let Some(result) = commands.join_next().await {
                    if !result.unwrap() { failures += 1; }
                }
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
            if std::env::var_os("AZAMI_LOCK_PROBE_SWEEP").is_some() {
                tokio::time::sleep(Duration::from_secs(32)).await;
            }
            eprintln!("LOCK_FAILURES {failures}");
            heartbeat.finish().await;
            server.abort();
            assert!(server.await.unwrap_err().is_cancelled());
            assert_eq!(failures, 0);
            return;
        }
