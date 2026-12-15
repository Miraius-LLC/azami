import { readFileSync, writeFileSync } from "node:fs";

function replace(path: string, before: string, after: string) {
  const source = readFileSync(path, "utf8");
  if (source.split(before).length !== 2) throw Error("Expected unique marker in " + path + ": " + before);
  writeFileSync(path, source.replace(before, () => after));
}

const client = "packages/client/src/lib.rs";
const connector = readFileSync(new URL("./connector.rs", import.meta.url), "utf8");
replace(client, "#[derive(Clone)]\nstruct OriginTransport {", connector + "\n#[derive(Clone)]\nstruct OriginTransport {");
replace(client, "HyperClient<HttpsConnector<HttpConnector>, ClientBody>", "HyperClient<MeasuredConnector<HttpsConnector<HttpConnector>>, ClientBody>");
replace(client, "http: builder.build(connector),", "http: builder.build(MeasuredConnector(connector)),");
replace("packages/client/Cargo.toml", 'tokio.workspace = true', 'tokio.workspace = true\ntower-service = "0.3"');
const lock = "Cargo.lock";
const lockSource = readFileSync(lock, "utf8");
const clientLock = lockSource.match(/name = "azami-client"[\s\S]*?(?=\[\[package\]\])/u)?.[0];
if (!clientLock) throw Error("Client lock entry missing");
replace(lock, clientLock, clientLock.replace(' "tokio",\n', ' "tokio",\n "tower-service",\n'));
replace(client, "        let pending_response = self.http.request(request);\n        let observation", [
  '        let probe = std::env::var_os("AZAMI_READ_PROBE").is_some();',
  '        let method = probe.then(|| request.uri().path().rsplit(\'/\').next().unwrap_or("unknown").to_owned());',
  '        let delay = std::env::var("AZAMI_READ_PROBE_DELAY_MS").ok().and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);',
  "        let browser = self.http.clone();",
  "        let observation",
].join("\n"));
replace(client, "            let response = pending_response.await.map_err(|error| {", [
  "            let started = std::time::Instant::now();",
  "            let mut imposed = std::time::Duration::ZERO;",
  "            if delay > 0 {",
  "                let sleeping = std::time::Instant::now();",
  "                tokio::time::sleep(Duration::from_micros(delay * 500)).await;",
  "                imposed += sleeping.elapsed();",
  "            }",
  "            let response = browser.request(request).await.map_err(|error| {",
].join("\n"));
replace(client, "            Ok(response.map(|body| ObservedBody { body, observation }))", [
  "            if delay > 0 {",
  "                let sleeping = std::time::Instant::now();",
  "                tokio::time::sleep(Duration::from_micros(delay * 500)).await;",
  "                imposed += sleeping.elapsed();",
  "            }",
  "            let profile = method.map(|method| (method, started, imposed));",
  "            Ok(response.map(|body| ObservedBody { body, observation, profile }))",
].join("\n"));
replace(client, "struct ObservedBody {\n    body: Incoming,", [
  "struct ObservedBody {",
  "    profile: Option<(String, std::time::Instant, Duration)>,",
  "    body: Incoming,",
].join("\n"));
replace(client, "impl Body for ObservedBody {", [
  "impl Drop for ObservedBody {",
  "    fn drop(&mut self) {",
  "        if let Some((method, started, imposed)) = &self.profile {",
  '            eprintln!("PROFILE_RPC {method} {} {}", started.elapsed().as_nanos(), imposed.as_nanos());',
  "        }",
  "    }",
  "}",
  "impl Body for ObservedBody {",
].join("\n"));
const cli = "apps/azami/src/main.rs";
replace(cli, "    Client::validate_endpoint(origin).map_err(worker_failure)?;", [
  "    let probe = std::time::Instant::now();",
  "    Client::validate_endpoint(origin).map_err(worker_failure)?;",
].join("\n"));
replace(cli, "        .ok_or(Failure::WorkerEnrollmentMissing)?;\n    Client::new(", [
  "        .ok_or(Failure::WorkerEnrollmentMissing)?;",
  '    if std::env::var_os("AZAMI_READ_PROBE").is_some() {',
  '        eprintln!("PROFILE_LOCAL credential_store {}", probe.elapsed().as_nanos());',
  "    }",
  "    Client::new(",
].join("\n"));
replace("plugins/herdr/src/worker.rs", "        Box::pin(crate::observation::observe(Arc::clone(&self.socket)))", [
  "        Box::pin(async move {",
  "            let probe = std::time::Instant::now();",
  "            let result = crate::observation::observe(Arc::clone(&self.socket)).await;",
  '            if std::env::var_os("AZAMI_READ_PROBE").is_some() {',
  '                eprintln!("PROFILE_LOCAL herdr_observe {}", probe.elapsed().as_nanos());',
  "            }",
  "            result",
  "        })",
].join("\n"));
const server = "apps/server/src/lib.rs";
replace(server, "    next.run(request).instrument(span).await", [
  "    async move {",
  "        let now = Instant::now();",
  "        let result = next.run(request).await;",
  '        tracing::trace!(target: "ledger_read_profile", sample_ns = now.elapsed().as_nanos() as u64);',
  "        result",
  "    }.instrument(span).await",
].join("\n"));

const test = "apps/azami/tests/cli_smoke.rs";
const setupTail = "            ),\n        );\n        let mut definition";
const setupDeadline = "                \"version = 1\\nserver_url = '{}'\\n[client]\\nunary_deadline_ms = 1200\\n\",\n                fixture.origin\n" + setupTail;
replace(test, setupDeadline, [
  "                \"version = 1\\nserver_url = '{}'\\n[client]\\nunary_deadline_ms = {}\\n\",",
  "                fixture.origin,",
  '                if std::env::var_os("AZAMI_READ_PROBE_DB_ONLY").is_some() { 10000 } else { 1200 }',
  setupTail,
].join("\n"));
replace(test, "            let inventory = azami_storage::Storage::connect(&fixture.database_url).await.unwrap();", [
  '            let seed_url = std::env::var("AZAMI_READ_PROBE_SEED_URL").unwrap_or_else(|_| fixture.database_url.clone());',
  "            let inventory = azami_storage::Storage::connect(&seed_url).await.unwrap();",
].join("\n"));
replace(test, '                    1 => ("progress", vec!["task", "write", &assignments[actor].0.0, "--team", run,\n                        "--kind", "progress"], Some("Synthetic mixed workload Progress")),',
  '                    1 => ("list", vec!["task", "list", "--team", run], None),');
replace(test, '                    .env("AZAMI_LOCK_PROBE_COMMAND", &label)',
  '                    .env("AZAMI_LOCK_PROBE_COMMAND", &label)\n                    .env("AZAMI_READ_PROBE", "1")\n                    .env("AZAMI_READ_PROBE_DELAY_MS", phase.strip_prefix("delay").unwrap_or("0"))');
replace(test, "                let expected_task = assignments[actor].0.0.clone();\n", "");
replace(test, '                        "progress" => payload["report_id"].is_string() &&\n                            payload.get("task_id").is_none_or(|scope| scope == expected_task.as_str()),',
  '                        "list" => output.status.success() && value.is_object(),');
replace(test, "                    let payload = &value[\"result\"];", [
  "                    for line in String::from_utf8_lossy(&output.stderr).lines().filter(|line| line.starts_with(\"PROFILE_\")) {",
  '                        eprintln!("PROFILE_CLIENT {label} {line}");',
  "                    }",
  '                    let payload = &value["result"];',
].join("\n"));
const loop = readFileSync(new URL("./waves.rs", import.meta.url), "utf8").trimEnd();
const text = readFileSync(test, "utf8");
const from = text.indexOf("            for actor in 0..actors.len() {\n                if !issue(\"serial\"");
const until = text.indexOf('            eprintln!("LOCK_FAILURES {failures}");', from);
if (from === -1 || until === -1) throw Error("Fixture loop missing");
writeFileSync(test, text.slice(0, from) + loop + "\n" + text.slice(until));
replace(test, "        complete: bool,\n    }", "        complete: bool,\n        elapsed_s: f64,\n        sample_ns: u64,\n        summary: String,\n    }");
replace(test, '                "probe_rpc" => self.rpc = value.to_owned(),', '                "probe_rpc" => self.rpc = value.to_owned(),\n                "summary" => self.summary = value.split_ascii_whitespace().next().unwrap_or("unknown").to_owned(),');
replace(test, "                \"hold_ns\" => self.hold_ns = value,", '                "hold_ns" => self.hold_ns = value,\n                "sample_ns" => self.sample_ns = value,');
const probeBool = '        fn record_bool(&mut self, field: &tracing::field::Field, value: bool) {\n            if field.name() == "complete" { self.complete = value; }';
replace(test, probeBool, [
  "        fn record_f64(&mut self, field: &tracing::field::Field, value: f64) {",
  '            if field.name() == "elapsed_secs" { self.elapsed_s = value; }',
  "        }",
  probeBool,
].join("\n"));
replace(test, '            if event.metadata().target() != "ledger_lock_probe"\n                || !WRITER_PROBE_ENABLED.load(std::sync::atomic::Ordering::Relaxed) { return; }',
  '            let target = event.metadata().target();\n            if !["ledger_lock_probe", "ledger_read_profile", "sqlx::query"].contains(&target)\n                || !WRITER_PROBE_ENABLED.load(std::sync::atomic::Ordering::Relaxed) { return; }');
replace(test, '            eprintln!("LOCK_SAMPLE {} {} {} {} {}", if command.is_empty() { "background" } else { &command },',
  '            if !command.starts_with("delay") { return; }\n            if target == "sqlx::query" {\n                eprintln!("PROFILE_SQL {command} {rpc} {} {:.0}", fields.summary, fields.elapsed_s * 1e9);\n                return;\n            }\n            if target == "ledger_read_profile" {\n                eprintln!("PROFILE_SERVER {command} {rpc} {}", fields.sample_ns);\n                return;\n            }\n            eprintln!("LOCK_SAMPLE {} {} {} {} {}", if command.is_empty() { "background" } else { &command },');
