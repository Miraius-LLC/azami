
import { readFileSync, writeFileSync } from "node:fs";

function replace(path: string, before: string, after: string) {
  const source = readFileSync(path, "utf8");
  if (source.split(before).length !== 2) throw Error("Expected unique marker: " + path + " " + before);
  writeFileSync(path, source.replace(before, () => after));
}

const server = "apps/server/src/workers/formation_entry.rs";
const candidate = process.argv.includes("--candidate");
const fixedHold = process.argv.includes("--fixed-hold");
replace(server, "                Ok(WireResult::WrittenTask(Box::new(response.body)))",
  '                tracing::trace!(target: "hot_wait_probe", boundary = "commit");\n                Ok(WireResult::WrittenTask(Box::new(response.body)))');
replace(server, "        let mut result = WaitReportBatch::default();", [
  '        let matched = pages.iter().flatten().flat_map(|page| &page.entries)',
  '            .any(|entry| entry.report.id.0 == "report:watch-fresh");',
  '        tracing::trace!(target: "hot_wait_probe", boundary = if matched { "found" } else { "poll" });',
  '        let mut result = WaitReportBatch::default();',
].join("\n"));
const gate = [
  '        if let WireCommand::ReadWaitBatch(wait) = &command',
  '            && wait.visits.iter().any(|visit| visit.task_id.starts_with("task:watch-target-"))',
  '        {',
  '            tracing::trace!(target: "hot_wait_probe", boundary = "rpc");',
  '            if let Ok(gate) = std::env::var("AZAMI_HELD_GATE") {',
  '                static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);',
  '                let call = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;',
  '                if call == ' + (fixedHold ? '2' : candidate ? '4' : '7') + ' {',
  '                    tracing::trace!(target: "hot_wait_probe", boundary = "before_read");',
  '                    while !std::path::Path::new(&gate).exists() {',
  '                        tokio::time::sleep(std::time::Duration::from_millis(1)).await;',
  '                    }',
  '                }',
  '            }',
  '        }',
  '        let (origin, digest) = request_credential(&ctx)?;',
].join("\n");
replace(server, "        let (origin, digest) = request_credential(&ctx)?;", gate);

const smoke = "apps/azami/tests/cli_smoke.rs";
const marker = "    #[derive(Clone, Default)]\n    struct SqlExchanges";
replace(smoke, marker, "    static HOT_WATCH: std::sync::Mutex<Option<tokio::sync::mpsc::UnboundedSender<(String, std::time::Instant)>>> = std::sync::Mutex::new(None);\n\n    #[cfg(unix)]\n" + marker);
replace(smoke, '            if event.metadata().target() != "sqlx::query" {', [
  '            if event.metadata().target() == "hot_wait_probe" {',
  '                let mut fields = SqlFields::default();',
  '                event.record(&mut fields);',
  '                if let Some(tx) = HOT_WATCH.lock().unwrap().as_ref() {',
  '                    let _ = tx.send((fields.probe, std::time::Instant::now()));',
  '                }',
  '                return;',
  '            }',
  '            if event.metadata().target() != "sqlx::query" {',
].join("\n"));
replace(smoke, "        statement: Option<Statement>,", "        statement: Option<Statement>, probe: String,");
replace(smoke, '            if field.name() == "summary" {', '            if field.name() == "boundary" { self.probe = value.to_owned(); }\n            if field.name() == "summary" {');
replace(smoke, "            if let Some(kind) = fields.statement", [
  '            if let Some(kind) = &fields.statement',
  '                && std::env::var("AZAMI_HOT_WATCH").is_ok_and(|cohort| cohort.starts_with("idle-"))',
  '                && let Some(tx) = HOT_WATCH.lock().unwrap().as_ref()',
  '            {',
  '                let mark = match kind {',
  '                    Statement::Commit => "begin",',
  '                    Statement::Rollback => "rollback",',
  '                    Statement::Other => "sql",',
  '                };',
  '                let _ = tx.send((mark.to_owned(), std::time::Instant::now()));',
  '            }',
  '            if let Some(kind) = fields.statement',
].join("\n"));
replace(smoke, "        sql.check(keep_active);", '        if std::env::var_os("AZAMI_HOT_WATCH").is_none() { sql.check(keep_active); }');
replace(smoke, "            for index in 0..additional_teams {",
  '            if let Ok(cohort) = std::env::var("AZAMI_HOT_WATCH") {\n' +
  readFileSync(new URL("./scenario.rs", import.meta.url), "utf8") +
  '\n            }\n            for index in 0..additional_teams {');
replace(smoke, "    async fn postgres_member_cli_round_trip_budget() {", [
  '    async fn postgres_member_cli_round_trip_budget() {',
  '        if std::env::var_os("AZAMI_HOT_WATCH").is_some() {',
  '            postgres_member_cli_round_trip_fixture("AZAMI_TEST_POSTGRES_ROUND_TRIPS_URL", 0, false).await;',
  '            return;',
  '        }',
].join("\n"));
