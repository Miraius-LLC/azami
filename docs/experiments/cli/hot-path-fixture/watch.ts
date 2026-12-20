// Additional boundary markers in the expendable CLI smoke fixture.
import { readFileSync, writeFileSync } from "node:fs";

function replace(path: string, before: string, after: string) {
  const source = readFileSync(path, "utf8");
  if (source.split(before).length !== 2) throw Error(`Expected one marker in ${path}`);
  writeFileSync(path, source.replace(before, () => after));
}

const server = "apps/server/src/workers/formation_entry.rs";
replace(server, "                Ok(WireResult::WrittenTask(Box::new(response.body)))", `
+                tracing::trace!(target: "hot_wait_probe", boundary = "commit");
+                Ok(WireResult::WrittenTask(Box::new(response.body)))`.replaceAll("\n+", "\n"));
replace(server, "        let mut result = WaitReportBatch::default();", `
        let matched = pages.iter().flatten().flat_map(|page| &page.entries)
            .any(|entry| entry.report.id.0 == "report:watch-fresh");
        tracing::trace!(target: "hot_wait_probe", boundary = if matched { "found" } else { "poll" });
        let mut result = WaitReportBatch::default();`);

const smoke = "apps/azami/tests/cli_smoke.rs";
replace(smoke, "    #[derive(Clone, Default)]\n    struct SqlExchanges", `    static HOT_WATCH: std::sync::Mutex<Option<tokio::sync::mpsc::UnboundedSender<(String, std::time::Instant)>>> = std::sync::Mutex::new(None);

    #[cfg(unix)]
    #[derive(Clone, Default)]
    struct SqlExchanges`);
replace(smoke, '            if event.metadata().target() != "sqlx::query" {', `
            if event.metadata().target() == "hot_wait_probe" {
                let mut fields = SqlFields::default();
                event.record(&mut fields);
                if let Some(tx) = HOT_WATCH.lock().unwrap().as_ref() {
                    let _ = tx.send((fields.probe, std::time::Instant::now()));
                }
                return;
            }
            if event.metadata().target() != "sqlx::query" {`);
replace(smoke, "        statement: Option<Statement>,", "        statement: Option<Statement>, probe: String,");
replace(smoke, '            if field.name() == "summary" {', '            if field.name() == "boundary" { self.probe = value.to_owned(); }\n            if field.name() == "summary" {');
replace(smoke, "        sql.check(keep_active);", '        if std::env::var_os("AZAMI_HOT_WATCH").is_none() { sql.check(keep_active); }');
replace(smoke, "            for index in 0..additional_teams {", `
            if let Ok(cohort) = std::env::var("AZAMI_HOT_WATCH") {
                let count = if cohort == "eight" { 8 } else { 1 };
                let kind = if cohort == "progress" { "progress" } else { "result" };
                let phase = if cohort == "cap" { 6 } else { 1 };
                let mut offers = worker.subscribe_deliveries().await.unwrap();
                let mut tasks = Vec::new();
                for index in 0..count {
                    let id = format!("watch-target-{index}");
                    let out = invoke("lead-pane", &["task", "create", "--team", run,
                        "--member", "reviewer", "--summary", "Read a synthetic report",
                        "--acceptance", "Find the marker", "--command-id", &id], None).await.unwrap();
                    assert!(out.status.success(), "{out:?}");
                    let offer = timeout(Duration::from_secs(3), offers.receive()).await.unwrap().unwrap().unwrap();
                    assert_eq!(offer.delivery_id, format!("delivery:{id}"));
                    tasks.push(format!("task:{id}"));
                }
                let task = tasks.last().unwrap();
                let parse = |out: std::process::Output| {
                    assert!(out.status.success(), "{out:?}");
                    serde_json::from_slice::<serde_json::Value>(&out.stdout).unwrap()
                };
                let mut wait = vec!["task", "wait", "--team", run, "--timeout", "25"];
                wait.extend(tasks.iter().map(String::as_str));
                let cursor = if kind == "progress" {
                    wait.push("--progress");
                    parse(invoke_seated("review-pane", &["task", "write", "--team", run,
                        "--task", task, "--kind", kind, "--command-id", "watch-old"]).await.unwrap_or_else(|_| unreachable!()));
                    unreachable!()
                } else { String::new() };
                if !cursor.is_empty() { wait.extend(["--after", &cursor]); }
                let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
                *HOT_WATCH.lock().unwrap() = Some(tx);
                let origin = std::time::Instant::now();
                let waiter = invoke_seated("lead-pane", &wait);
                let reading = tokio::spawn(async move {
                    let result = waiter.await.unwrap();
                    (result, origin.elapsed().as_nanos())
                });
                let mut empty = 0;
                while empty < phase {
                    let (mark, at) = timeout(Duration::from_secs(15), rx.recv()).await.unwrap().unwrap();
                    assert_eq!(mark, "poll");
                    let ns = at.duration_since(origin).as_nanos();
                    eprintln!("WATCH_POLL {cohort} {ns}");
                    empty += 1;
                }
                let writer_start = origin.elapsed().as_nanos();
                const BODY: &str = "Synthetic body readable after wait";
                let written = parse(invoke("review-pane", &["task", "write", "--team", run,
                    "--task", task, "--kind", kind, "--command-id", "watch-fresh"], Some(BODY)).await.unwrap());
                let writer_exit = origin.elapsed().as_nanos();
                assert!(written.to_string().contains("report:watch-fresh"));
                let mut commit = None;
                let found = loop {
                    let (mark, at) = timeout(Duration::from_secs(12), rx.recv()).await.unwrap().unwrap();
                    let ns = at.duration_since(origin).as_nanos();
                    match mark.as_str() {
                        "commit" => commit = Some(ns),
                        "found" => break ns,
                        "poll" => { empty += 1; eprintln!("WATCH_POLL {cohort} {ns}"); }
                        _ => unreachable!(),
                    }
                };
                let (waited, wait_exit) = reading.await.unwrap();
                assert!(!String::from_utf8_lossy(&waited.stdout).contains(BODY));
                let waited = parse(waited);
                assert_eq!(waited["result"]["task_id"], task.as_str());
                assert_eq!(waited["result"]["report_id"], "report:watch-fresh");
                assert_eq!(waited["result"]["kind"], kind);
                let read = parse(invoke_seated("lead-pane", &["task", "read", "--team", run, "--task", task]).await.unwrap());
                let read_exit = origin.elapsed().as_nanos();
                assert!(read.to_string().contains(BODY));
                *HOT_WATCH.lock().unwrap() = None;
                eprintln!("WATCH_SAMPLE {cohort} {empty} {writer_start} {} {writer_exit} {found} {wait_exit} {read_exit}", commit.unwrap());
                heartbeat.finish().await;
                server.abort();
                assert!(server.await.unwrap_err().is_cancelled());
                return;
            }
            for index in 0..additional_teams {`);
replace(smoke, `                    parse(invoke_seated("review-pane", &["task", "write", "--team", run,
                        "--task", task, "--kind", kind, "--command-id", "watch-old"]).await.unwrap_or_else(|_| unreachable!()));
                    unreachable!()`, `                    parse(invoke("review-pane", &["task", "write", "--team", run,
                        "--task", task, "--kind", kind, "--command-id", "watch-old"], Some("Previous progress")).await.unwrap());
                    let earlier = parse(invoke_seated("lead-pane", &wait).await.unwrap());
                    assert_eq!(earlier["result"]["report_id"], "report:watch-old");
                    earlier["result"]["next_cursor"].as_str().unwrap().to_owned()`);
replace(smoke, "    async fn postgres_member_cli_round_trip_budget() {", `
    async fn postgres_member_cli_round_trip_budget() {
        if std::env::var_os("AZAMI_HOT_WATCH").is_some() {
            postgres_member_cli_round_trip_fixture("AZAMI_TEST_POSTGRES_ROUND_TRIPS_URL", 0, false).await;
            return;
        }`);
if (process.argv.includes("--replacement")) {
  replace(server, "        let scope = RequestedEntry::try_from(&request).map_err(EntryError::rpc_error)?;",
    `        let scope = RequestedEntry::try_from(&request).map_err(EntryError::rpc_error)?;
        if scope.route == Route::TaskWait {
            tracing::trace!(target: "hot_wait_probe", boundary = "prepare");
        }`);
  replace(smoke, "                let mut empty = 0;", "                let mut empty = 0;\n                let mut prepares = 0;");
  replace(smoke, '                    assert_eq!(mark, "poll");',
    '                    if mark == "prepare" { prepares += 1; continue; }\n                    assert_eq!(mark, "poll");');
  replace(smoke, "                let writer_start = origin.elapsed().as_nanos();", `
                let (heartbeat, server) = if cohort == "swap" {
                    let replacing = std::time::Instant::now();
                    heartbeat.finish().await;
                    server.abort();
                    assert!(server.await.unwrap_err().is_cancelled());
                    let server = fixture.start().await;
                    let worker = worker_client.connect_input_worker(report(), true).await.unwrap();
                    worker.report_observations(
                        1,
                        WorkerObservationReport::Snapshot(Box::new(ObservationSnapshot {
                            panes: panes(), ..Default::default()
                        })),
                    ).await.unwrap();
                    eprintln!("WATCH_SWAP {}", replacing.elapsed().as_nanos());
                    (FixtureHeartbeat::start(&worker), server)
                } else { (heartbeat, server) };
                let writer_start = origin.elapsed().as_nanos();`);
  replace(smoke, '                        "commit" => commit = Some(ns),',
    '                        "prepare" => prepares += 1,\n                        "commit" => commit = Some(ns),');
  replace(smoke, '                eprintln!("WATCH_SAMPLE {cohort}',
    '                assert!(cohort != "swap" || prepares >= 2);\n                eprintln!("WATCH_PREPARES {cohort} {prepares}");\n                eprintln!("WATCH_SAMPLE {cohort}');
}
if (process.argv.includes("--replacement")) {
  replace(smoke, "                let reading = tokio::spawn(async move {",
    "                let mut reading = tokio::spawn(async move {");
  replace(smoke, "                    let (mark, at) = timeout(Duration::from_secs(12), rx.recv()).await.unwrap().unwrap();", `
                    let (mark, at) = tokio::select! {
                        biased;
                        event = timeout(Duration::from_secs(12), rx.recv()) => event.unwrap().unwrap(),
                        result = &mut reading => {
                            let (out, _) = result.unwrap();
                            let code = serde_json::from_slice::<serde_json::Value>(&out.stderr).ok()
                                .and_then(|value| value["code"].as_str().map(str::to_owned))
                                .unwrap_or_else(|| "no-structured-error".into());
                            eprintln!("WATCH_EARLY_EXIT {cohort} {} {code}", out.status.code().unwrap_or(-1));
                            panic!("wait exited before matching server poll");
                        }
                    };`);
}
if (process.argv.includes("--wire")) {
  const client = "packages/client/src/formation_entry.rs";
  replace(client, '            rejected_proof(&error, self.issuer.as_ref())\n                .unwrap_or_else(|| self.owner.classify_formation_read_error(error))',
    `            if std::env::var_os("AZAMI_HOT_WATCH_TRACE").is_some() {
                let message = match error.message.as_deref() {
                    Some(value @ ("formation_preparation_rejected" | "run_actor_required" | "member_binding_rejected" | "registry_unavailable")) => value,
                    _ => "other",
                };
                eprintln!("WATCH_WIRE {:?} {message} original_issuer={} response_issuer={}",
                    error.code, self.issuer.is_some(), formation_issuer(error.response_headers()).is_some());
            }
            rejected_proof(&error, self.issuer.as_ref())
                .unwrap_or_else(|| self.owner.classify_formation_read_error(error))`);
  replace(smoke, '                .arg("--json")\n                .args(args);\n            tokio::task::spawn_blocking(move || command.output().unwrap())',
    '                .env("AZAMI_HOT_WATCH_TRACE", "1")\n                .arg("--json")\n                .args(args);\n            tokio::task::spawn_blocking(move || command.output().unwrap())');
  replace(smoke, '                            let code = serde_json::from_slice::<serde_json::Value>(&out.stderr).ok()',
    `                            let stderr = String::from_utf8_lossy(&out.stderr);
                            for line in stderr.lines().filter(|line| line.starts_with("WATCH_WIRE ")) {
                                eprintln!("{line}");
                            }
                            let error = stderr.lines().find(|line| line.starts_with('{')).unwrap_or("");
                            let code = serde_json::from_str::<serde_json::Value>(error).ok()`);
  replace(smoke, '                            panic!("wait exited before matching server poll");',
    `                            let fresh = parse(invoke_seated("lead-pane", &["task", "read", "--team", run, "--task", task]).await.unwrap());
                            assert!(fresh.to_string().contains(BODY));
                            eprintln!("WATCH_FRESH_READ {cohort} retained");
                            panic!("wait exited before matching server poll");`);
}
