import { readFileSync, writeFileSync } from "node:fs";

function replace(path: string, marker: string, replacement: string) {
  const source = readFileSync(path, "utf8");
  if (source.split(marker).length !== 2) throw Error(`Expected one marker in ${path}: ${marker}`);
  writeFileSync(path, source.replace(marker, () => replacement));
}

const here = (file: string) => readFileSync(new URL(file, import.meta.url), "utf8");
const smoke = "apps/azami/tests/cli_smoke.rs";
const client = "packages/client/src/lib.rs";
const server = "apps/server/src/lib.rs";
const prior = '    #[cfg(unix)]\n    #[tokio::test]\n    #[ignore = "requires a dedicated disposable PostgreSQL database supplied by CI"]\n';
const test = "    async fn postgres_member_cli_round_trip_budget() {";
replace(smoke, prior + test, here("./layer.rs") + "\n\n" + prior + test);
const idle = new URL("../../../storage/fixtures/idle-history/", import.meta.url);
const storage = "packages/storage/src/ledger.rs";
writeFileSync(storage, readFileSync(storage, "utf8") + "\n" + readFileSync(new URL("storage.rs", idle), "utf8"));
replace("packages/storage/Cargo.toml", "[dependencies]", '[dependencies]\nnix = { version = "0.32", features = ["time"] }');
const lock = readFileSync("Cargo.lock", "utf8");
for (const [crate, existing, dependency] of [
  ["azami-storage", "hex", "nix"],
  ["azami-client", "tokio", "tower-service"],
]) {
  const stanza = lock.match(new RegExp(`name = "${crate}"[\\s\\S]*?(?=\\[\\[package\\]\\])`))?.[0];
  if (!stanza) throw Error(`Missing lock entry: ${crate}`);
  replace("Cargo.lock", stanza, stanza.replace(` "${existing}",\n`, ` "${existing}",\n "${dependency}",\n`));
}
replace(storage, "                .map_err(|_| LedgerError::Read)?;\n            decode_history(rows)",
  '                .map_err(|_| LedgerError::Read)?;\n            if first_sequence == i64::MIN { tracing::trace!(target: "census_history", rows = rows.len() as u64); }\n            decode_history(rows)');
replace("packages/storage/src/postgres.rs", '        .await?;\n    Ok(())\n}\n\npub(super) async fn migrate(',
  '        .await?;\n    tracing::trace!(target: "census_lock", "ledger writer lock acquired");\n    Ok(())\n}\n\npub(super) async fn migrate(');

const connector = readFileSync(new URL("../../../storage/fixtures/live-read-latency/connector.rs", import.meta.url), "utf8");
replace(client, "#[derive(Clone)]\nstruct OriginTransport {", connector + "\n#[derive(Clone)]\nstruct OriginTransport {");
replace(client, "HyperClient<HttpsConnector<HttpConnector>, ClientBody>",
  "HyperClient<MeasuredConnector<HttpsConnector<HttpConnector>>, ClientBody>");
replace(client, "http: builder.build(connector),", "http: builder.build(MeasuredConnector(connector)),");
replace("packages/client/Cargo.toml", "tokio.workspace = true", 'tokio.workspace = true\ntower-service = "0.3"');
replace(client, "        let pending_response = self.http.request(request);", `
        let mut request = request;
        if let Ok(tag) = std::env::var("AZAMI_CENSUS_SAMPLE") {
            request.headers_mut().insert("x-azami-census-sample", tag.parse().unwrap());
            let path = request.uri().path();
            let method = if path.starts_with("/worker/registrations/") { "RevokeWorker" }
                else { path.rsplit('/').next().unwrap_or("unknown") };
            eprintln!("CENSUS_RPC {method}");
        }
        let pending_response = self.http.request(request);`);
replace(server, '        "ledger_api",\n        command_entry,', `        "ledger_api",
        census_sample = request.headers().get("x-azami-census-sample").and_then(|value| value.to_str().ok()).unwrap_or(""),
        command_entry,`);
replace(smoke, '        let run = "run:member-cli";\n        if addition == Addition::Messages {',
  '        let run = "run:member-cli";\n' + here("./scenario.rs") + "\n        if addition == Addition::Messages {");

replace(server, '    let response = builder\n        .build()\n        .map_err(ReadinessError::ClientSetup)?\n        .get(format!("http://{address}/readyz"))\n        .send()',
  `    let mut probe = builder
        .build()
        .map_err(ReadinessError::ClientSetup)?
        .get(format!("http://{address}/readyz"));
    let measured = std::env::var("AZAMI_CENSUS_SAMPLE").ok();
    if let Some(tag) = &measured {
        probe = probe.header("x-azami-census-sample", tag);
        eprintln!("CENSUS_RPC readyz");
    }
    let response = probe.send()`);
replace(server, '    match response.status() {\n        StatusCode::OK => Ok(ReadinessStatus::Ready),',
  `    if measured.is_some() { eprintln!("PROFILE_CONNECTION tcp 0 true"); }
    match response.status() {
        StatusCode::OK => Ok(ReadinessStatus::Ready),`);
replace(server, '    metrics::with_metrics(probes, metrics)', `    metrics::with_metrics(probes, metrics).layer(middleware::from_fn(
        |request: axum::extract::Request, next: middleware::Next| async move {
            let span = tracing::trace_span!("ledger_api",
                census_sample = request.headers().get("x-azami-census-sample")
                    .and_then(|value| value.to_str().ok()).unwrap_or(""));
            next.run(request).instrument(span).await
        },
    ))`);

// Streaming discovery and occupancy lookups visit complete histories
// without using the range reader.
replace(storage, "            validate_seating_envelopes(&history)?;\n            visit(&mut history)?;",
  '            tracing::trace!(target: "census_history", rows = history.len() as u64);\n            validate_seating_envelopes(&history)?;\n            visit(&mut history)?;');
replace(storage, "        validate_seating_envelopes(&history)?;\n        visit(&mut history)?;",
  '        tracing::trace!(target: "census_history", rows = history.len() as u64);\n        validate_seating_envelopes(&history)?;\n        visit(&mut history)?;');
replace("packages/storage/src/ledger/team_names.rs", "    let allocation = first.allocation_event_id.clone();",
  '    tracing::trace!(target: "census_history", rows = rows.len() as u64);\n    let allocation = first.allocation_event_id.clone();');
