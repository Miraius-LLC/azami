        if std::env::var_os("AZAMI_LATENCY_CENSUS").is_some() {
            let mut nodes = vec![enrollment.node_id.clone()];
            let mut peers = vec![worker.clone()];
            for index in 1..=2 {
                let enrolled = super::enrolled_worker::seed(&fixture.database_url, &fixture.origin).await;
                nodes.push(enrolled.node_id);
                let peer = Client::new(&fixture.origin, 7000, Credential::Worker(enrolled.credential))
                    .unwrap()
                    .with_delivery_offers()
                    .connect_input_worker(report(), true)
                    .await
                    .unwrap();
                peer.report_observations(1, WorkerObservationReport::Snapshot(Box::new(ObservationSnapshot {
                    panes: vec![ObservedPane {
                        pane_id: format!("fixture-pane-{index}"),
                        session: ObservedSession {
                            session_id: format!("fixture-session-{index}"),
                            ..Default::default()
                        }.into(),
                        ..Default::default()
                    }],
                    ..Default::default()
                }))).await.unwrap();
                peers.push(peer);
            }
            let storage = azami_storage::Storage::connect(&fixture.database_url).await.unwrap();
            let rows = 11_800;
            let digest = storage.seed_idle_history(&azami_formation::RunId(run.into()), &nodes, rows, 24)
                .await.unwrap();
            println!("CENSUS_SEED {rows} {} 24 {digest}", nodes.len());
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
            let sample = |round: usize, case: &'static str, args: &[&str]| {
                let invocation = invoke("lead-pane", args, None);
                async move {
                    let began = crate::delay_trace::epoch();
                    let start = std::time::Instant::now();
                    let output = invocation.await.unwrap();
                    let ns = start.elapsed().as_nanos();
                    crate::delay_trace::trace(case, round, began, start, &output);
                    assert!(output.status.success(), "{case} failed");
                    println!("{case}\t{round}\t0\t{ns}");
                    serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap()
                }
            };
            for round in 0..=12 {
                let added = sample(round, "member-add", &[
                    "member", "add", "helper-3@work-c", "--team", run,
                ]).await;
                let member = added["result"]["added"].as_array().unwrap().iter()
                    .find(|entry| entry["role_id"] == "helper-3").unwrap()["member_id"].as_str().unwrap();
                let movement = format!("helper-4={member}");
                sample(round, "member-move", &["member", "move", &movement, "--team", run]).await;
                sample(round, "member-delete", &["member", "delete", member, "--team", run]).await;
            }
            assert!(subscribers.iter().all(|thread| !thread.is_finished()));
            for thread in subscribers { thread.abort(); }
            for beat in beats { beat.finish().await; }
            heartbeat.finish().await;
            herdr.abort();
            server.abort();
            assert!(server.await.unwrap_err().is_cancelled());
            return;
        }
