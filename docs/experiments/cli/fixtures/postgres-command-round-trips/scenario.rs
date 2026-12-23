        if let Ok(rounds) = std::env::var("AZAMI_CENSUS_ROUNDS") {
            let rounds: usize = rounds.parse().unwrap();
            fixture.directory.write("aux.toml", "version = 1\nid = 'aux'\ncoordinator = 'owner'\n[[roles]]\nid = 'owner'\n");
            let sample = async |round: usize, case: &str, pane: &str, args: &[&str], body: Option<&str>| {
                let label = format!("{round:02}/{case}");
                let measured = !case.starts_with("setup");
                let marking = |phase: &str| {
                    let url = std::env::var("AZAMI_CENSUS_URL").unwrap();
                    let query = format!("SELECT 'azami_census_{phase}/{label}'");
                    assert!(std::process::Command::new("psql").args(["-XqAt", "-v", "ON_ERROR_STOP=1", &url, "-c", &query])
                        .stdout(Stdio::null()).status().unwrap().success());
                };
                let mut child = fixture.directory.azami();
                child.env("HERDR_PANE_ID", pane)
                    .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &socket)
                    .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped())
                    .arg("--json").args(args);
                if measured {
                    marking("begin");
                    child.env("AZAMI_READ_PROBE", "1");
                }
                let body = body.map(str::to_owned);
                let output = tokio::task::spawn_blocking(move || {
                    if body.is_some() {
                        child.stdin(Stdio::piped());
                    }
                    let mut child = child.spawn().unwrap();
                    if let Some(body) = body {
                        child.stdin.take().unwrap().write_all(body.as_bytes()).unwrap();
                    }
                    child.wait_with_output().unwrap()
                }).await.unwrap();
                if measured {
                    marking("end");
                }
                let stderr = String::from_utf8_lossy(&output.stderr);
                if measured {
                    let mut connections = 0;
                    let mut rpc = 0;
                    for line in stderr.lines() {
                        if line.starts_with("PROFILE_CONNECTION ") && line.ends_with(" true") {
                            connections += 1;
                        }
                        if let Some(method) = line.strip_prefix("CENSUS_RPC ") {
                            println!("CENSUS_RPC {label} {method}");
                            rpc += 1;
                        }
                    }
                    println!("CENSUS_SAMPLE {label} {} {connections} {rpc}", output.status.code().unwrap_or(-1));
                }
                if case == "server-node-list" && !output.status.success() {
                    eprintln!("CENSUS_UNAVAILABLE {label} {stderr}");
                    return serde_json::Value::Null;
                }
                assert!(output.status.success(), "{label} {args:?} failed: {stderr}\n{}", String::from_utf8_lossy(&output.stdout));
                serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap()
            };
            let message = sample(0, "setup-message", "lead-pane",
                &["message", "write", "member", "--member", "reviewer", "--team", run], Some("Census Message.")).await;
            let message = message["result"]["message_id"].as_str().unwrap();
            for round in 0..=rounds {
                let close_key = format!("census-close-{round:02}");
                let cancel_key = format!("census-cancel-{round:02}");
                let create_key = format!("census-create-{round:02}");
                let close_task = format!("task:{close_key}");
                let cancel_task = format!("task:{cancel_key}");
                let aux = format!("census-aux-{round:02}");
                let aux_team = format!("run:{aux}");
                let rename = format!("census-main-{round:02}");
                for key in [&close_key, &cancel_key] {
                    sample(round, "setup-task", "lead-pane", &["task", "create", "reviewer", "--team", run,
                        "--summary", "Census Task.", "--acceptance", "Send Result.", "--command-id", key], None).await;
                }
                sample(round, "task-write", "review-pane", &["task", "write", &close_task, "--team", run,
                    "--kind", "result"], Some("Census Result.")).await;
                let mut cases = vec![
                    ("team-list", "lead-pane", vec!["team", "list"], None),
                    ("team-show", "lead-pane", vec!["team", "show", "--team", run], None),
                    ("team-rename", "lead-pane", vec!["team", "rename", run, "--name", &rename, "--command-id", &rename], None),
                    ("member-list", "lead-pane", vec!["member", "list", "--team", run], None),
                    ("member-show", "lead-pane", vec!["member", "show"], None),
                    ("pane-list", "lead-pane", vec!["pane", "list"], None),
                    ("server-node-list", "lead-pane", vec!["server", "node", "list"], None),
                    ("task-list", "review-pane", vec!["task", "list", "--team", run], None),
                    ("task-read", "lead-pane", vec!["task", "read", &close_task, "--team", run], None),
                    ("task-wait", "lead-pane", vec!["task", "wait", &close_task, "--team", run, "--timeout", "10"], None),
                    ("task-create", "lead-pane", vec!["task", "create", "reviewer", "--team", run,
                         "--summary", "Census Task.", "--acceptance", "Send Result.", "--command-id", &create_key], None),
                    ("task-cancel", "lead-pane", vec!["task", "cancel", &cancel_task, "--team", run, "--reason", "Census cancellation"], None),
                    ("message-read", "review-pane", vec!["message", "read", message, "--team", run], None),
                    ("message-list", "lead-pane", vec!["message", "list", "--sent", "--team", run], None),
                    ("message-write", "lead-pane", vec!["message", "write", "member", "--member", "reviewer", "--team", run], Some("Census Message.")),
                ];
                if round % 2 != 0 { cases.reverse(); }
                for (case, pane, args, body) in cases {
                    sample(round, case, pane, &args, body).await;
                }
                sample(round, "task-close", "lead-pane", &["task", "close", &close_task, "--team", run], None).await;
                sample(round, "team-create", "lead-pane", &["team", "create", &aux, "--operator", "--formation", "aux.toml",
                    "--seat", "owner=auxiliary@work-d", "--command-id", &aux], None).await;
                sample(round, "team-close", "lead-pane", &["team", "close", &aux_team, "--operator"], None).await;
                let added = sample(round, "member-add", "lead-pane", &["member", "add", "helper-3@work-c", "--team", run], None).await;
                let member = added["result"]["added"].as_array().unwrap()
                    .iter().find(|member| member["role_id"] == "helper-3").unwrap()["member_id"].as_str().unwrap();
                let movement = format!("helper-4={member}");
                sample(round, "member-move", "lead-pane", &["member", "move", &movement, "--team", run], None).await;
                sample(round, "member-delete", "lead-pane", &["member", "delete", member, "--team", run], None).await;
            }
            heartbeat.finish().await;
            herdr.abort();
            server.abort();
            assert!(server.await.unwrap_err().is_cancelled());
            return;
        }
