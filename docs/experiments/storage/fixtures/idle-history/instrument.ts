import { readFileSync, writeFileSync } from "node:fs";

function replace(file: string, marker: string, replacement: string) {
  const source = readFileSync(file, "utf8");
  if (source.split(marker).length !== 2) throw Error("Expected unique probe marker in " + file + ": " + marker);
  writeFileSync(file, source.replace(marker, () => replacement));
}

function wrap(file: string, method: string, label: string) {
  const source = readFileSync(file, "utf8");
  const start = source.indexOf(`fn ${method}(`);
  if (start === -1) throw Error("Missing method " + method);
  const body = source.indexOf("{", start);
  const end = source.indexOf("\n    }", body);
  if (end === -1) throw Error("Missing method ending " + method);
  const wrapper = file.endsWith("/ledger.rs") ? "idle_probe" : "super::idle_probe";
  writeFileSync(file, source.slice(0, body + 1) + `\n        ${wrapper}("${label}", async {`
    + source.slice(body + 1, end) + "\n        }).await" + source.slice(end));
}

const ledger = "packages/storage/src/ledger.rs";
writeFileSync(ledger, readFileSync(ledger, "utf8") + "\n" + readFileSync(new URL("./storage.rs", import.meta.url), "utf8"));
replace("packages/storage/src/lib.rs", "pub use ledger::messages;",
  "pub use ledger::messages;\npub use ledger::{idle_probe, idle_probe_cpu};");
replace("packages/storage/Cargo.toml", "[dependencies]", '[dependencies]\nnix = { version = "0.32", features = ["time"] }');
const lock = "Cargo.lock";
const dep = readFileSync(lock, "utf8").match(/name = "azami-storage"[\s\S]*?(?=\[\[package\]\])/u)?.[0];
if (!dep) throw Error("Storage Cargo lock entry missing");
replace(lock, dep, dep.replace(' "hex",\n', ' "hex",\n "nix",\n'));
wrap(ledger, "pending_delivery_reoffers", "ordinary-reoffer");
wrap("packages/storage/src/ledger/recovery.rs", "deferred_delivery_candidates", "deferred-scan");
wrap("packages/storage/src/ledger/cancellation.rs", "cancellation_offer_candidates", "cancellation-scan");
wrap("packages/storage/src/ledger/message_notices.rs", "scan_message_notice_candidates", "message-notice-scan");
wrap("packages/storage/src/ledger/messages.rs", "sweep_messages", "message-sweep");
wrap("packages/storage/src/ledger/report_content.rs", "purge_expired_report_bodies", "report-purge");

replace(ledger, "                .map_err(|_| LedgerError::Read)?;\n            decode_history(rows)", [
  "                .map_err(|_| LedgerError::Read)?;",
  '            if tracing::enabled!(target: "idle_history", tracing::Level::TRACE) {',
  "                let data_bytes = rows.iter().map(idle_event_row_bytes).sum::<usize>();",
  '                tracing::trace!(target: "idle_history", rows = rows.len() as u64, data_bytes = data_bytes as u64);',
  "            }",
  "            decode_history(rows)",
].join("\n"));

const server = "apps/server/src/lib.rs";
replace(server, "    next.run(request).instrument(span).await", [
  '    let probe = procedure.rsplit(\'/\').next().unwrap_or("other").to_owned();',
  "    azami_storage::idle_probe(&probe, next.run(request).instrument(span)).await",
].join("\n"));
replace(server, "reader.renew_with_retry().await",
  'azami_storage::idle_probe("reader-renewal", reader.renew_with_retry()).await');

const smoke = "apps/azami/tests/cli_smoke.rs";
const testMarker = "    async fn postgres_member_cli_round_trip_budget() {";
const prior = '    #[cfg(unix)]\n    #[tokio::test]\n    #[ignore = "requires a dedicated disposable PostgreSQL database supplied by CI"]\n';
replace(smoke, prior + testMarker, readFileSync(new URL("./layer.rs", import.meta.url), "utf8") + "\n" + prior + testMarker);
const scenarioMarker = '        let run = "run:member-cli";\n        if addition == Addition::Messages {';
replace(smoke, scenarioMarker, '        let run = "run:member-cli";\n'
  + readFileSync(new URL("./scenario.rs", import.meta.url), "utf8")
  + "        if addition == Addition::Messages {");
