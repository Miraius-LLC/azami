                fixture.directory.write("xdg/azami/config.toml", &format!("version = 1\nserver_url = '{}'\n", fixture.origin));
                let mut parts = cohort.split('-');
                let mode = parts.next().unwrap();
                let count: usize = parts.next().unwrap().parse().unwrap();
                let candidate = std::env::var_os("AZAMI_HELD_CANDIDATE").is_some();
                let fixed_hold = candidate && std::env::var_os("AZAMI_FIXED_HOLD").is_some();
                let mut offers = worker.subscribe_deliveries().await.unwrap();
                let mut tasks = Vec::new();
                for index in 0..=count {
                    let id = format!("watch-target-{index}");
                    let out = invoke("lead-pane", &["task", "create", "--team", run,
                        "--member", "reviewer", "--summary", "Read a synthetic report",
                        "--acceptance", "Find the marker", "--command-id", &id], None).await.unwrap();
                    assert!(out.status.success(), "{out:?}");
                    let offer = timeout(Duration::from_secs(3), offers.receive()).await.unwrap().unwrap().unwrap();
                    assert_eq!(offer.delivery_id, format!("delivery:{id}"));
                    tasks.push(format!("task:{id}"));
                }
                let noise = tasks.pop().unwrap();
                let task = tasks.last().unwrap();
                let parse = |out: std::process::Output| {
                    assert!(out.status.success(), "{out:?}");
                    serde_json::from_slice::<serde_json::Value>(&out.stdout).unwrap()
                };
                let limit = if mode == "idle" || mode == "cpu" { "15" } else { "45" };
                let mut wait = vec!["task", "wait", "--team", run, "--timeout", limit];
                wait.extend(tasks.iter().map(String::as_str));
                let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
                *HOT_WATCH.lock().unwrap() = Some(tx);
                let origin = std::time::Instant::now();
                let waiter = invoke_seated("lead-pane", &wait);
                let reading = tokio::spawn(async move {
                    let result = waiter.await.unwrap();
                    (result, origin.elapsed().as_nanos())
                });
                const BODY: &str = "Synthetic body readable after wait";
                if mode == "idle" {
                    let (out, wall) = reading.await.unwrap();
                    assert_eq!(out.status.code(), Some(7), "{out:?}");
                    let marks: Vec<_> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
                    let count = |name| marks.iter().filter(|(mark, _)| mark == name).count();
                    eprintln!("WATCH_IDLE {cohort} {wall} {} {} {} {} {}", count("rpc"),
                        count("sql"), count("begin"), count("rollback"), count("poll"));
                } else {
                    let mut empty = 0;
                    let per_sweep = if !candidate && count > 8 { 2 } else { 1 };
                    let sweeps = if fixed_hold {
                        if mode == "race" { 1 } else { 2 }
                    } else if count == 1 {
                        6 + usize::from(candidate)
                    } else {
                        3
                    };
                    let phase = sweeps * per_sweep;
                    while empty < phase {
                        let (mark, _) = timeout(Duration::from_secs(16), rx.recv()).await.unwrap().unwrap();
                        if mark == "poll" { empty += 1; }
                    }
                    if mode == "cpu" {
                        let cpu = || {
                            let output = std::process::Command::new("/bin/ps")
                                .args(["-o", "time=", "-p", &std::process::id().to_string()])
                                .output().unwrap();
                            assert!(output.status.success());
                            let text = String::from_utf8(output.stdout).unwrap();
                            text.trim().split(':').fold(0.0, |total, field| total * 60.0 + field.parse::<f64>().unwrap())
                        };
                        let start = std::time::Instant::now();
                        let initial_cpu = cpu();
                        for write in 0..40 {
                            let command_id = format!("noise-{write}");
                            parse(invoke("review-pane", &["task", "write", "--team", run,
                                "--task", &noise, "--kind", "progress", "--command-id", &command_id],
                                Some("Synthetic unrelated progress")).await.unwrap());
                            tokio::time::sleep(Duration::from_millis(30)).await;
                        }
                        let cpu_ms = (cpu() - initial_cpu) * 1000.0;
                        eprintln!("WATCH_CPU {cohort} {} {cpu_ms} 40", start.elapsed().as_nanos());
                    }
                    if mode == "race" {
                        while timeout(Duration::from_secs(12), rx.recv()).await.unwrap().unwrap().0 != "before_read" {}
                    }
                    let writer_start = origin.elapsed().as_nanos();
                    let written = parse(invoke("review-pane", &["task", "write", "--team", run,
                        "--task", task, "--kind", "result", "--command-id", "watch-fresh"],
                        Some(BODY)).await.unwrap());
                    let writer_exit = origin.elapsed().as_nanos();
                    assert!(written.to_string().contains("report:watch-fresh"));
                    if mode == "race" {
                        std::fs::write(std::env::var_os("AZAMI_HELD_GATE").unwrap(), b"committed").unwrap();
                    }
                    let mut commit = None;
                    let found = loop {
                        let (mark, at) = timeout(Duration::from_secs(12), rx.recv()).await.unwrap().unwrap();
                        let ns = at.duration_since(origin).as_nanos();
                        match mark.as_str() {
                            "commit" => commit = Some(ns),
                            "found" => break ns,
                            _ => {}
                        }
                    };
                    let (waited, wait_exit) = reading.await.unwrap();
                    let waited = parse(waited);
                    assert_eq!(waited["result"]["task_id"], task.as_str());
                    assert_eq!(waited["result"]["report_id"], "report:watch-fresh");
                    assert_eq!(waited["result"]["kind"], "result");
                    let body_exit = if candidate {
                        assert_eq!(waited["result"]["body"], BODY);
                        wait_exit
                    } else {
                        let read = parse(invoke_seated("lead-pane", &["task", "read", "--team", run,
                            "--task", task]).await.unwrap());
                        assert!(read.to_string().contains(BODY));
                        origin.elapsed().as_nanos()
                    };
                    eprintln!("WATCH_SAMPLE {cohort} {writer_start} {} {writer_exit} {found} {wait_exit} {body_exit}", commit.unwrap());
                }
                *HOT_WATCH.lock().unwrap() = None;
                heartbeat.finish().await;
                server.abort();
                assert!(server.await.unwrap_err().is_cancelled());
                return;
