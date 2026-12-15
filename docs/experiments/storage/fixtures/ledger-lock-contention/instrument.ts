
import { readFileSync, writeFileSync } from "node:fs";

function replace(path: string, before: string, after: string) {
  const source = readFileSync(path, "utf8");
  if (source.split(before).length !== 2) throw Error("Expected unique marker in " + path + ": " + before);
  writeFileSync(path, source.replace(before, () => after));
}

const ledger = "packages/storage/src/ledger.rs";
replace(ledger, "pub(crate) struct LedgerWriteTx(LedgerTransaction);",
  "pub(crate) struct LedgerWriteTx(LedgerTransaction, Option<(std::time::Duration, std::time::Instant)>);");
replace(ledger, "        let transaction = match &self.pool {\n            Pool::Sqlite(pool) => LedgerTransaction::Sqlite(", [
  "        let mut timing = None;",
  "        let transaction = match &self.pool {",
  "            Pool::Sqlite(pool) => LedgerTransaction::Sqlite(",
].join("\n"));
replace(ledger, "                if let Err(error) = crate::postgres::lock_ledger_writer(&mut transaction).await {", [
  '                let measuring = std::env::var_os("AZAMI_LOCK_PROBE_MEASURE").is_some();',
  "                let wait_started = measuring.then(std::time::Instant::now);",
  "                if let Err(error) = crate::postgres::lock_ledger_writer(&mut transaction).await {",
].join("\n"));
replace(ledger, "                LedgerTransaction::Postgres(transaction)\n            }\n        };\n        Ok(LedgerWriteTx(transaction))", [
  "                timing = wait_started.map(|start| {",
  "                    let granted = std::time::Instant::now();",
  "                    (granted.duration_since(start), granted)",
  "                });",
  "                LedgerTransaction::Postgres(transaction)",
  "            }",
  "        };",
  "        Ok(LedgerWriteTx(transaction, timing))",
].join("\n"));
replace(ledger, "    /// Report a success only after commit, or wait for rollback on rejection.\n    pub(crate) async fn finish<T>(self, outcome: Result<T, LedgerError>) -> Result<T, LedgerError> {\n        self.0.finish(outcome).await\n    }", [
  "    /// Report a success only after commit, or wait for rollback on rejection.",
  "    pub(crate) async fn finish<T>(self, outcome: Result<T, LedgerError>) -> Result<T, LedgerError> {",
  "        self.complete(outcome.is_ok()).await?;",
  "        outcome",
  "    }",
  "    async fn complete(self, commit: bool) -> Result<(), LedgerError> {",
  "        let started = self.1;",
  "        let completion = self.0.complete(commit).await;",
  "        if let Some((wait, granted)) = started {",
  '            tracing::trace!(target: "ledger_lock_probe", wait_ns = wait.as_nanos() as u64,',
  "                hold_ns = granted.elapsed().as_nanos() as u64, complete = completion.is_ok());",
  "        }",
  "        completion",
  "    }",
].join("\n"));
replace(ledger, "let completion = transaction.0.complete(outcome.is_ok()).await;",
  "let completion = transaction.complete(outcome.is_ok()).await;");
const messages = "packages/storage/src/ledger/messages.rs";
replace(messages, "tx.0.complete(true).await", "tx.complete(true).await");
replace(messages, "tx.0.complete(false).await", "tx.complete(false).await");
const names = "packages/storage/src/ledger/team_names.rs";
replace(names, "tx.0.complete(true)", "tx.complete(true)");
writeFileSync(ledger, readFileSync(ledger, "utf8") + "\n" + readFileSync(new URL("./seed.rs", import.meta.url), "utf8"));
const client = "packages/client/src/lib.rs";
replace(client, "    Ok(CallOptions::default()\n        .with_header(AUTHORIZATION, bearer.clone())\n        .with_timeout(remaining))", [
  "    let options = CallOptions::default()",
  "        .with_header(AUTHORIZATION, bearer.clone())",
  "        .with_timeout(remaining);",
  '    Ok(match std::env::var("AZAMI_LOCK_PROBE_COMMAND").ok().and_then(|s| s.parse::<HeaderValue>().ok()) {',
  '        Some(tag) => options.with_header("x-azami-lock-probe", tag),',
  "        None => options,",
  "    })",
].join("\n"));
const server = "apps/server/src/lib.rs";
replace(server, '        "ledger_api",\n        command_entry,', [
  '        "ledger_api",',
  '        probe_command = request.headers().get("x-azami-lock-probe").and_then(|value| value.to_str().ok()).unwrap_or(""),',
  '        probe_rpc = procedure,',
  '        command_entry,',
].join("\n"));
replace(server, "        match timeout(REPORT_PURGE_BUDGET, storage.sweep_messages()).await {", [
  "        match timeout(REPORT_PURGE_BUDGET, storage.sweep_messages().instrument(",
  '            tracing::trace_span!("ledger_api", probe_command = "background", probe_rpc = "sweep_messages")',
  "        )).await {",
].join("\n"));

const smoke = "apps/azami/tests/cli_smoke.rs";
const testMarker = "    async fn postgres_member_cli_round_trip_budget() {";
const prior = '    #[cfg(unix)]\n    #[tokio::test]\n    #[ignore = "requires a dedicated disposable PostgreSQL database supplied by CI"]\n';
replace(smoke, prior + testMarker, readFileSync(new URL("./probe-test.rs", import.meta.url), "utf8") + prior + testMarker);
replace(smoke, '            ["lead", "review", "work-a", "work-b", "work-c", "work-d"]\n                .into_iter()', '            ["lead", "review", "work-a", "work-b", "work-c", "work-d", "work-e", "work-f"]\n                .into_iter()');
replace(smoke, "        if addition != Addition::New {\n            for id in 1..=4 {", "        if addition != Addition::New {\n            for id in 1..=6 {");
replace(smoke, '                "review=reviewer@review",\n            ],\n            None,\n        )\n        .await\n        .unwrap();\n        assert!(start.status.success(), "{start:?}");\n        let run = "run:member-cli";\n        if addition == Addition::Messages {', [
  '                "review=reviewer@review",',
  '                "--seat", "helper-1=load-a@work-a",',
  '                "--seat", "helper-2=load-b@work-b",',
  '                "--seat", "helper-3=load-c@work-c",',
  '                "--seat", "helper-4=load-d@work-d",',
  '                "--seat", "helper-5=load-e@work-e",',
  '                "--seat", "helper-6=load-f@work-f",',
  "            ],",
  "            None,",
  "        )",
  "        .await",
  "        .unwrap();",
  '        assert!(start.status.success(), "{start:?}");',
  '        let run = "run:member-cli";',
  readFileSync(new URL("./scenario.rs", import.meta.url), "utf8").trimEnd(),
  "        if addition == Addition::Messages {",
].join("\n"));
replace(smoke, '                    let response = format!("{response}\\n");\n                    if stream\n                        .get_mut()', [
  '                    let response = if request.contains("session.snapshot") {',
  "                        let mut wire: serde_json::Value = serde_json::from_str(&response).unwrap();",
  '                        let panes = wire["result"]["snapshot"]["panes"].as_array_mut().unwrap();',
  '                        for name in ["work-e", "work-f"] {',
  '                            panes.push(serde_json::json!({"pane_id":format!("{name}-pane"),',
  '                                "agent_session":{"source":"fixture","agent":"claude","kind":"id","value":format!("{name}-session")}}));',
  "                        }",
  "                        wire.to_string()",
  "                    } else { response };",
  '                    let response = format!("{response}\\n");',
  "                    if stream",
  "                        .get_mut()",
].join("\n"));
