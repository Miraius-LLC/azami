                if matches!(mode, "capacity" | "drain") {
                    const WAITERS: usize = 32;
                    const BODY: &str = "Synthetic body after simultaneous waits";
                    let mut readers = Vec::with_capacity(WAITERS);
                    for _ in 0..WAITERS {
                        readers.push(invoke_seated("lead-pane", &wait));
                    }
                    let mut admitted = 0;
                    let mut snapshots = 0;
                    let mut holds = 0;
                    let mut batch_calls = 0;
                    let mut sql_statements = 0;
                    let mut sql_transactions = 0;
                    loop {
                        let (mark, _) = timeout(Duration::from_secs(10), rx.recv()).await.unwrap().unwrap();
                        match mark.as_str() {
                            "reader" => admitted += 1,
                            "poll" => snapshots += 1,
                            "sql" => sql_statements += 1,
                            "begin" | "rollback" => sql_transactions += 1,
                            _ if mark.starts_with("rpc:") => batch_calls += 1,
                            _ if mark.starts_with("holds:") => {
                                holds = holds.max(mark["holds:".len()..].parse::<usize>().unwrap());
                            }
                            _ => {}
                        }
                        if admitted == WAITERS && snapshots >= WAITERS && (!candidate || holds >= WAITERS) {
                            break;
                        }
                    }
                    eprintln!("WATCH_CONCURRENT {cohort} {admitted} {snapshots} {holds} {batch_calls} {}",
                        sql_statements + 2 * sql_transactions);
                    if mode == "capacity" {
                        let psql = std::path::PathBuf::from(std::env::var_os("PG_CLIENT_BIN").unwrap()).join("psql");
                        let database = std::env::var_os("AZAMI_TEST_POSTGRES_ROUND_TRIPS_URL").unwrap();
                        let output = std::process::Command::new(psql)
                            .arg(database)
                            .args(["-XAt", "-c", "SELECT count(*), count(*) FILTER (WHERE state = 'active'), count(*) FILTER (WHERE state LIKE '%in transaction%') FROM pg_stat_activity WHERE datname = current_database() AND pid <> pg_backend_pid()"])
                            .output().unwrap();
                        assert!(output.status.success(), "pool observation failed");
                        eprintln!("WATCH_POOL {cohort} {}", String::from_utf8(output.stdout).unwrap().trim());
                    }
                    let (server, heartbeat) = if mode == "drain" {
                        heartbeat.finish().await;
                        let pid = rustix::process::Pid::from_raw(std::process::id() as i32).unwrap();
                        let signal_at = std::time::Instant::now();
                        rustix::process::kill_process(pid, rustix::process::Signal::TERM).unwrap();
                        timeout(Duration::from_secs(6), server).await.unwrap().unwrap().unwrap();
                        eprintln!("WATCH_DRAIN {cohort} {}", signal_at.elapsed().as_nanos());
                        let server = fixture.start().await;
                        let worker = worker_client.connect_input_worker(report(), true).await.unwrap();
                        worker.report_observations(
                            1,
                            WorkerObservationReport::Snapshot(Box::new(ObservationSnapshot {
                                panes: panes(), ..Default::default()
                            })),
                        ).await.unwrap();
                        (server, FixtureHeartbeat::start(&worker))
                    } else {
                        (server, heartbeat)
                    };
                    let start_write = std::time::Instant::now();
                    let response = parse(invoke("review-pane", &["task", "write", "--team", run,
                        "--task", task, "--kind", "result", "--command-id", "watch-fresh"], Some(BODY)).await.unwrap());
                    assert!(response.to_string().contains("report:watch-fresh"));
                    eprintln!("WATCH_FOREGROUND {cohort} {}", start_write.elapsed().as_nanos());
                    for reader in readers {
                        let page = parse(timeout(Duration::from_secs(15), reader).await.unwrap().unwrap());
                        assert_eq!(page["result"]["task_id"], task.as_str());
                        assert_eq!(page["result"]["report_id"], "report:watch-fresh");
                        if candidate {
                            assert_eq!(page["result"]["body"], BODY);
                        }
                    }
                    if !candidate {
                        let body = parse(invoke_seated("lead-pane", &["task", "read", "--team", run, "--task", task]).await.unwrap());
                        assert!(body.to_string().contains(BODY));
                    }
                    eprintln!("WATCH_VERIFIED {cohort} {WAITERS}");
                    *HOT_WATCH.lock().unwrap() = None;
                    heartbeat.finish().await;
                    server.abort();
                    assert!(server.await.unwrap_err().is_cancelled());
                    return;
                }
