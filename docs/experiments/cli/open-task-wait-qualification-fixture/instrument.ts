// Apply to a disposable checkout of the preregistered revision.
import { readFileSync, writeFileSync } from "node:fs";

function replace(path: string, before: string, after: string) {
  const source = readFileSync(path, "utf8");
  if (source.split(before).length !== 2) throw Error(`Expected one marker in ${path}: ${before}`);
  writeFileSync(path, source.replace(before, () => after));
}

const entry = "apps/server/src/workers/formation_entry.rs";
const smoke = "apps/azami/tests/cli_smoke.rs";
replace("apps/server/src/lib.rs", '        "ledger_api",\n        command_entry,',
  '        "ledger_api",\n        probe_procedure = procedure,\n        command_entry,');
for (const name of ["prepare_formation_scope", "execute_formation_entry"]) {
  const generic = name === "execute_formation_entry" ? "<'a>" : "";
  const start = `    pub(super) async fn ${name}${generic}(`;
  replace(entry, start, `    #[tracing::instrument(level = "trace", skip_all, fields(probe_writer))]\n${start}`);
}
replace(entry, "        let scope = RequestedEntry::try_from(&request).map_err(EntryError::rpc_error)?;\n        if request.operator_message {",
  "        let scope = RequestedEntry::try_from(&request).map_err(EntryError::rpc_error)?;\n"
  + '        tracing::Span::current().record("probe_writer", scope.route == Route::TaskWrite);\n        if request.operator_message {');
replace(entry, "        let command = request.command;\n        let (origin, digest) = request_credential(&ctx)?;", [
  "        let command = request.command;",
  '        tracing::Span::current().record("probe_writer", matches!(command, Some(WireCommand::WriteTask(_))));',
  '        let action = match &command {',
  '            Some(WireCommand::OpenReportReader(_)) => "reader",',
  '            Some(WireCommand::ReadWaitBatch(_)) => "batch",',
  '            Some(WireCommand::ReadOpenWait(_)) => "open",',
  '            Some(WireCommand::ReadTask(_)) => "body",',
  '            Some(WireCommand::WriteTask(_)) => "writer",',
  '            _ => "other",',
  '        };',
  '        tracing::trace!(target: "hot_wait_probe", boundary = action);',
  "        let (origin, digest) = request_credential(&ctx)?;",
].join("\n"));
replace(entry, "            let (mut result, mut idle) = read(pending).await?;",
  "            let (mut result, mut idle) = read(pending).await?;\n"
  + '            if idle { tracing::trace!(target: "hot_wait_probe", boundary = "hold-idle"); }');
replace("apps/server/src/run_commands.rs", '    workers.report_committed(&run.0, &task.0);', [
  '    if id.0 == "report:watch-fresh" {',
  '        tracing::trace!(target: "hot_wait_probe", boundary = "commit");',
  '    }',
  '    workers.report_committed(&run.0, &task.0);',
].join("\n"));

replace(smoke, "    async fn postgres_member_cli_round_trip_budget() {", [
  '    async fn postgres_member_cli_round_trip_budget() {',
  '        if std::env::var_os("AZAMI_HOT_WATCH").is_some() {',
  '            use tracing_subscriber::prelude::*;',
  '            let sql = SqlExchanges::default();',
  '            let _subscriber = tracing::subscriber::set_default(tracing_subscriber::registry().with(sql));',
  '            member_report_contract(ServerFixture::new("held-wait-cost"), Addition::Count {',
  '                additional_teams: 0, keep_active: false,',
  '            }, None).await;',
  '            return;',
  '        }',
].join("\n"));
const marker = "    #[derive(Clone, Default)]\n    struct SqlExchanges";
replace(smoke, marker,
  '    static HOT_WATCH: std::sync::Mutex<Option<tokio::sync::mpsc::UnboundedSender<(String, std::time::Instant)>>> = std::sync::Mutex::new(None);\n\n    #[cfg(unix)]\n' + marker);
replace(smoke, "    struct CommandRequest {", "    struct ReportWriter;\n\n    #[cfg(unix)]\n    struct CommandRequest {");
replace(smoke, "            if !fields.worker_heartbeat {", [
  "            if !fields.worker_heartbeat {",
  '                if let Some(tx) = HOT_WATCH.lock().unwrap().as_ref() {',
  '                    let _ = tx.send((format!("rpc:{}", fields.procedure), std::time::Instant::now()));',
  '                }',
].join("\n"));
replace(smoke, '        fn on_event(\n            &self,\n            event: &tracing::Event<\'_>,', [
  '        fn on_record(&self, id: &tracing::Id, values: &tracing::span::Record<\'_>, ctx: tracing_subscriber::layer::Context<\'_, S>) {',
  '            let mut fields = SqlFields::default();',
  '            values.record(&mut fields);',
  '            if fields.writer && let Some(span) = ctx.span(id) {',
  '                span.extensions_mut().insert(ReportWriter);',
  '                if let Some(tx) = HOT_WATCH.lock().unwrap().as_ref() {',
  '                    let _ = tx.send(("writer-rpc".into(), std::time::Instant::now()));',
  '                }',
  '            }',
  '        }',
  '        fn on_event(',
  '            &self,',
  '            event: &tracing::Event<\'_>,',
].join("\n"));
replace(smoke, '            if event.metadata().target() != "sqlx::query" {', [
  '            if event.metadata().target() == "hot_wait_probe" {',
  '                if let Some(tx) = HOT_WATCH.lock().unwrap().as_ref() {',
  '                    let mut fields = SqlFields::default();',
  '                    event.record(&mut fields);',
  '                    let _ = tx.send((fields.boundary, std::time::Instant::now()));',
  '                }',
  '                return;',
  '            }',
  '            if event.metadata().target() != "sqlx::query" {',
].join("\n"));
replace(smoke, "            let mut member_auth = false;",
  "            let mut writer = false;\n            let mut member_auth = false;");
replace(smoke, "                member_auth |= span.name() == \"member_entry_auth\";",
  "                writer |= span.extensions().get::<ReportWriter>().is_some();\n                member_auth |= span.name() == \"member_entry_auth\";");
replace(smoke, '            if let Some(kind) = fields.statement', [
  '            if !writer && let Some(tx) = HOT_WATCH.lock().unwrap().as_ref() {',
  '                if fields.sql_statement {',
  '                    let _ = tx.send(("sql".into(), std::time::Instant::now()));',
  '                }',
  '                if fields.history_range {',
  '                    let _ = tx.send((format!("rows:{}", fields.rows), std::time::Instant::now()));',
  '                }',
  '            }',
  '            if let Some(kind) = fields.statement',
].join("\n"));
replace(smoke, "        worker_heartbeat: bool,\n        command_entry: bool,",
  "        worker_heartbeat: bool,\n        command_entry: bool,\n        boundary: String,\n        procedure: String,\n        writer: bool,\n        sql_statement: bool,");
replace(smoke, '                "command_entry" => self.command_entry = value,',
  '                "command_entry" => self.command_entry = value,\n                "probe_writer" => self.writer = value,');
replace(smoke, '            if field.name() == "db.statement" {', [
  '            match field.name() {',
  '                "boundary" => self.boundary = value.to_owned(),',
  '                "probe_procedure" => self.procedure = value.to_owned(),',
  '                "summary" => self.sql_statement = match value.split_whitespace().next() {',
  '                    Some("BEGIN" | "COMMIT" | "ROLLBACK") | None => false,',
  '                    Some(_) => true,',
  '                },',
  '                _ => {}',
  '            }',
  '            if field.name() == "db.statement" {',
].join("\n"));
replace(smoke, '            if std::env::var_os("AZAMI_OPEN_WAIT_COST").is_some() {\n                let create',
  '            if let Ok(cohort) = std::env::var("AZAMI_HOT_WATCH") {\n'
  + readFileSync(new URL("./scenario.rs", import.meta.url), "utf8")
  + '\n            }\n            if std::env::var_os("AZAMI_OPEN_WAIT_COST").is_some() {\n                let create');
