        if let Some(control) = std::env::var_os("AZAMI_SURVEY_CONTROL") {
            write_member_config(&format!(
                "version = 1\nserver_url = '{}'\n[client]\nunary_deadline_ms = 1200\n",
                fixture.origin,
            ));
            let target = seed(
                &worker_client, "member-cli-target",
                [("lead", "leader", "work-d"), ("review", "reviewer", "work-c")],
            ).await.run_id;
            let listener = UnixListener::bind(&control).unwrap();
            let read_gate = async || {
                let (connection, _) = listener.accept().await.unwrap();
                let mut input = BufReader::new(connection);
                let mut line = String::new();
                input.read_line(&mut line).await.unwrap();
                assert_eq!(line.trim(), "measure");
                input.into_inner()
            };
            let mut gate = None;
            let measure = async |index: usize, label: &str, args: &[&str], body: Option<&str>| {
                let sql = std::env::var_os("AZAMI_SURVEY_SQL").is_some();
                if sql {
                    tracing::dispatcher::get_default(|dispatcher| {
                        if let Some(counts) = dispatcher.downcast_ref::<SqlExchanges>() {
                            counts.start(label);
                        }
                    });
                }
                let began = std::time::Instant::now();
                let output = invoke("lead-pane", args, body).await.unwrap();
                let elapsed = began.elapsed().as_nanos();
                let exit = output.status.code().unwrap_or(-1);
                println!("sample\t{label}\t{index}\t{exit}\t{elapsed}");
                if exit != 0 {
                    let diagnostic = serde_json::from_slice::<serde_json::Value>(&output.stderr)
                        .ok().and_then(|value| value["code"].as_str().map(str::to_owned));
                    println!("failure\t{label}\t{index}\t{exit}\t{diagnostic:?}");
                }
                if sql {
                    tracing::dispatcher::get_default(|dispatcher| {
                        if let Some(counts) = dispatcher.downcast_ref::<SqlExchanges>() {
                            counts.survey_counts(label);
                        }
                    });
                }
            };
            let warmups = 2;
            let rounds = std::env::var("AZAMI_SURVEY_ROUNDS").unwrap().parse::<usize>().unwrap();
            let snapshot = |omit: Option<&str>| {
                WorkerObservationReport::Snapshot(Box::new(ObservationSnapshot {
                    panes: panes().into_iter().filter(|pane| Some(pane.pane_id.as_str()) != omit).collect(),
                    ..Default::default()
                }))
            };
            for index in 0..warmups + rounds {
                if index == warmups {
                    println!("survey-ready");
                    gate = Some(read_gate().await);
                }
                measure(index, "message-write-member", &["message", "write", "member", "review"], Some("Synthetic benchmark Message.")).await;
                measure(index, "message-write-team", &["message", "write", &target, "--team", run], Some("Synthetic cross-Team benchmark Message.")).await;
                measure(index, "local-member-show", &["member", "show"], None).await;
                measure(index, "local-member-list", &["member", "list"], None).await;
                measure(index, "local-message-list", &["message", "list"], None).await;
                measure(index, "local-message-list-undelivered", &["message", "list", "--undelivered"], None).await;
                measure(index, "member-add-vacant", &["member", "add", "helper-1@work-a"], None).await;
                let id = invoke("lead-pane", &["member", "list", run], None).await.unwrap();
                assert!(id.status.success());
                let found = serde_json::from_slice::<serde_json::Value>(&id.stdout).unwrap();
                let id = found["result"]["contexts"][0]["message_recipients"]
                    .as_array().unwrap().iter().find(|role| role["role_id"] == "helper-1")
                    .and_then(|role| role["member_id"].as_str()).unwrap();
                measure(index, "member-move-role", &["member", "move", id, "--role", "helper-2"], None).await;
                // A valid recovery requires the source conversation to be gone.
                let sequence = 2 + u64::try_from(index).unwrap() * 2;
                worker.report_observations(sequence, snapshot(Some("work-a-pane"))).await.unwrap();
                measure(index, "member-move-window", &["member", "move", id, "work-b-pane", "--team", run], None).await;
                measure(index, "member-delete", &["member", "delete", &id], None).await;
                worker.report_observations(sequence + 1, snapshot(None)).await.unwrap();
                let new_role = format!("added-{index}@work-b");
                measure(index, "member-add-new-role", &["member", "add", "--new-role", &new_role], None).await;
                let id = invoke("lead-pane", &["member", "list", run], None).await.unwrap();
                assert!(id.status.success());
                let found = serde_json::from_slice::<serde_json::Value>(&id.stdout).unwrap();
                let name = format!("added-{index}");
                let id = found["result"]["contexts"][0]["message_recipients"]
                    .as_array().unwrap().iter().find(|role| role["role_id"] == name)
                    .and_then(|role| role["member_id"].as_str()).unwrap();
                let removal = invoke("lead-pane", &["member", "delete", id], None).await.unwrap();
                assert!(removal.status.success());
            }
            heartbeat.finish().await;
            herdr.abort();
            server.abort();
            assert!(server.await.unwrap_err().is_cancelled());
            gate.unwrap().write_all(b"done\n").await.unwrap();
            return;
        }
