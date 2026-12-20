                // Reuse the held-wait fixture's seated CLI, Team, report wake,
                // and shutdown boundary. Sample one fresh Ledger per process.
                const BODY: &str = "Synthetic body readable after wait";
                let open = std::env::var_os("AZAMI_HELD_CANDIDATE").is_some();
                fixture.directory.write(
                    "xdg/azami/config.toml",
                    &format!("version = 1\nserver_url = '{}'\n", fixture.origin),
                );
                let parse = |out: std::process::Output| {
                    assert!(out.status.success(), "{out:?}");
                    serde_json::from_slice::<serde_json::Value>(&out.stdout).unwrap()
                };
                let mut tasks = Vec::new();
                let mut offers = worker.subscribe_deliveries().await.unwrap();
                for index in 0..8 {
                    let id = format!("watch-target-{index}");
                    parse(invoke("lead-pane", &["task", "create", "--team", run,
                        "--member", "reviewer", "--summary", "Read a synthetic report",
                        "--acceptance", "Find the marker", "--command-id", &id], None).await.unwrap());
                    let offer = timeout(Duration::from_secs(3), offers.receive()).await.unwrap().unwrap().unwrap();
                    assert_eq!(offer.delivery_id, format!("delivery:{id}"));
                    tasks.push(format!("task:{id}"));
                }
                let task = tasks.last().unwrap();
                let write = async |task: &str, kind: &str, id: &str, body: &str| {
                    let written = parse(invoke("review-pane", &["task", "write", "--team", run,
                        "--task", task, "--kind", kind, "--command-id", id], Some(body)).await.unwrap());
                    assert_eq!(written["result"]["report_id"], format!("report:{id}"));
                };
                if cohort == "history" {
                    for index in 0..256 {
                        write(&tasks[index % tasks.len()], "progress", &format!("watch-history-{index}"),
                            "Synthetic historical progress").await;
                    }
                }
                let mut wait = vec!["task", "wait", "--team", run, "--timeout", "45"];
                if !open {
                    wait.extend(tasks.iter().map(String::as_str));
                }
                if cohort == "fast" {
                    write(task, "result", "watch-fresh", BODY).await;
                }
                let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
                *HOT_WATCH.lock().unwrap() = Some(tx);
                let started = std::time::Instant::now();
                let mut marks = Vec::new();
                let mut await_holds = async |count: usize| {
                    let mut idle = 0;
                    while idle < count {
                        let mark = timeout(Duration::from_secs(16), rx.recv()).await.unwrap().unwrap();
                        idle += usize::from(mark.0 == "hold-idle");
                        marks.push(mark);
                    }
                };

                if cohort == "drain" {
                    assert!(!open);
                    let readers: Vec<_> = (0..32).map(|_| invoke_seated("lead-pane", &wait)).collect();
                    await_holds(32).await;
                    assert!(started.elapsed() < Duration::from_secs(5), "initial holds may have expired");
                    heartbeat.finish().await;
                    let pid = rustix::process::Pid::from_raw(std::process::id() as i32).unwrap();
                    let signal_at = std::time::Instant::now();
                    rustix::process::kill_process(pid, rustix::process::Signal::TERM).unwrap();
                    timeout(Duration::from_secs(6), server).await.unwrap().unwrap().unwrap();
                    let drain_ns = signal_at.elapsed().as_nanos();
                    let server = fixture.start().await;
                    let worker = worker_client.connect_input_worker(report(), true).await.unwrap();
                    worker.report_observations(1, WorkerObservationReport::Snapshot(Box::new(
                        ObservationSnapshot { panes: panes(), ..Default::default() },
                    ))).await.unwrap();
                    let heartbeat = FixtureHeartbeat::start(&worker);
                    write(task, "result", "watch-fresh", BODY).await;
                    for reader in readers {
                        let result = parse(timeout(Duration::from_secs(15), reader).await.unwrap().unwrap());
                        assert_eq!(result["result"]["task_id"], task.as_str());
                        assert_eq!(result["result"]["body"], BODY);
                    }
                    eprintln!("WATCH_DRAIN {drain_ns} 32");
                    *HOT_WATCH.lock().unwrap() = None;
                    heartbeat.finish().await;
                    server.abort();
                    assert!(server.await.unwrap_err().is_cancelled());
                    return;
                }

                let waiter = invoke_seated("lead-pane", &wait);
                let reading = tokio::spawn(async move {
                    let output = waiter.await.unwrap();
                    (output, std::time::Instant::now())
                });
                if cohort != "fast" {
                    await_holds(if cohort == "idle" { 3 } else { 1 }).await;
                    if cohort == "idle" {
                        assert!(started.elapsed() >= Duration::from_secs(9));
                    }
                    if cohort == "mixed" {
                        for index in 0..12 {
                            write(&tasks[index % tasks.len()], "progress", &format!("watch-mixed-{index}"),
                                "Synthetic unrelated progress").await;
                            tokio::time::sleep(Duration::from_millis(20)).await;
                        }
                    }
                    write(task, "result", "watch-fresh", BODY).await;
                }
                let (output, finished) = timeout(Duration::from_secs(10), reading).await.unwrap().unwrap();
                let result = parse(output);
                assert_eq!(result["result"]["task_id"], task.as_str());
                assert_eq!(result["result"]["report_id"], "report:watch-fresh");
                assert_eq!(result["result"]["kind"], "result");
                assert_eq!(result["result"]["body"], BODY);
                *HOT_WATCH.lock().unwrap() = None;
                marks.extend(std::iter::from_fn(|| rx.try_recv().ok()));
                let count = |key| marks.iter().filter(|(mark, _)| mark == key).count();
                let procedures: Vec<_> = marks.iter().filter_map(|(mark, _)| mark.strip_prefix("rpc:")).collect();
                let extra: Vec<_> = procedures.iter().filter(|procedure|
                    !procedure.ends_with("/PrepareFormationEntry") && !procedure.ends_with("/ExecuteFormationEntry")
                ).collect();
                assert!(extra.is_empty(), "{extra:?}");
                let rpc = procedures.len() - count("writer-rpc");
                let prepare = procedures.iter().filter(|path| path.ends_with("/PrepareFormationEntry")).count();
                assert_eq!(prepare - (count("writer-rpc") - count("writer")), 1);
                assert_eq!(count("other"), 0);
                if open {
                    assert_eq!(count("reader") + count("batch") + count("body"), 0);
                    assert_eq!(count("open") + 1, rpc);
                } else {
                    assert_eq!(count("reader"), 1);
                    assert_eq!(count("body"), 1);
                    assert_eq!(count("batch") + 3, rpc);
                }
                if cohort == "fast" { assert_eq!(rpc, if open { 2 } else { 4 }); }
                let rows: u64 = marks.iter().filter_map(|(mark, _)| mark.strip_prefix("rows:"))
                    .map(|value| value.parse::<u64>().unwrap()).sum();
                assert!(rows > 0 && count("sql") > 0);
                let commit_ns = if cohort == "fast" {
                    0
                } else {
                    assert_eq!(count("commit"), 1);
                    finished.checked_duration_since(marks.iter().find(|mark| mark.0 == "commit").unwrap().1)
                        .unwrap().as_nanos()
                };
                eprintln!("WATCH_SAMPLE {cohort} {} {rpc} {} {rows} {} {} {} {} {commit_ns} {}",
                    if open { "open" } else { "explicit" }, count("sql"), count("reader"),
                    count("batch"), count("open"), count("body"), finished.duration_since(started).as_nanos());
                heartbeat.finish().await;
                server.abort();
                assert!(server.await.unwrap_err().is_cancelled());
                return;
