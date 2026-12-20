// Apply to an expendable copy of 95375abf; never to a deployment checkout.
import { readFileSync, writeFileSync } from "node:fs";
const change = (path: string, from: string, to: string) => {
  const content = readFileSync(path, "utf8");
  if (content.split(from).length !== 2) throw Error(`Unexpected marker in ${path}`);
  writeFileSync(path, content.replace(from, () => to));
};
const main = "apps/azami/src/main.rs";
change(main, "fn main() -> ExitCode {", `fn main() -> ExitCode {
    if std::env::var_os("AZAMI_HOT_PROBE").is_some() {
        eprintln!("HOT_CHILD main {}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos());
    }`);
change(main, "    let writes_result = matches!(", `    if std::env::var_os("AZAMI_HOT_PROBE").is_some() {
        eprintln!("HOT_CHILD runtime {}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos());
    }
    let writes_result = matches!(`);
change("plugins/herdr/src/worker.rs", "Box::pin(crate::observation::observe(Arc::clone(&self.socket)))", `Box::pin(async move {
            let started = std::time::Instant::now();
            let result = crate::observation::observe(Arc::clone(&self.socket)).await;
            if std::env::var_os("AZAMI_HOT_PROBE").is_some() {
                eprintln!("HOT_CHILD observe {}", started.elapsed().as_nanos());
            }
            result
        })`);
change("packages/client/src/lib.rs", "        let pending_response = self.http.request(request);", `        let started = std::time::Instant::now();
        let route = request.uri().path().rsplit('/').next().unwrap_or("").to_owned();
        let pending_response = self.http.request(request);`);
change("packages/client/src/lib.rs", "            if response.status().is_redirection() {", `            if std::env::var_os("AZAMI_HOT_PROBE").is_some() {
                eprintln!("HOT_CHILD http {} {}", route, started.elapsed().as_nanos());
            }
            if response.status().is_redirection() {`);
const markRender = `    let _hot_render = super::HotRender::start();`;
change(main, "fn main() -> ExitCode {", `struct HotRender(Option<std::time::Instant>);
impl HotRender {
    fn start() -> Self {
        Self(std::env::var_os("AZAMI_HOT_PROBE").is_some().then(std::time::Instant::now))
    }
}
impl Drop for HotRender {
    fn drop(&mut self) {
        if let Some(started) = self.0 {
            eprintln!("HOT_CHILD render {}", started.elapsed().as_nanos());
        }
    }
}

fn main() -> ExitCode {`);
for (const [path, signature] of [
  ["apps/azami/src/formation_entry.rs", "    let mut statuses;\n    let mut pages;"],
  ["apps/azami/src/team_messages.rs", "    let result = if json {\n        let mut result = receipt_json(receipt);"],
  ["apps/azami/src/team_messages.rs", "    let mut output = io::stdout().lock();\n    if json {"],
] as const) change(path, signature, `${markRender}\n${signature}`);
change(main, "    state.write_match(&matched, output, json, language)", "    let _hot_render = HotRender::start();\n    state.write_match(&matched, output, json, language)");
change("apps/server/src/lib.rs", '        "ledger_api",\n        command_entry,', '        "ledger_api",\n        procedure,\n        command_entry,');
const smoke = "apps/azami/tests/cli_smoke.rs";
change(smoke, '                if addition == Addition::Messages && ["work-a-pane", "work-b-pane"].contains(&pane)\n                {', `                let hot = matches!(addition, Addition::Count { additional_teams: 0, .. } | Addition::Messages)
                    && matches!(args.get(..2), Some(["task", "read" | "list" | "wait"] | ["team", "show"] | ["message", "read" | "write"]));
                let label = format!("{}-{}", args[0], args[1]);
                if hot { command.env("AZAMI_HOT_PROBE", "1"); }
                if addition == Addition::Messages && ["work-a-pane", "work-b-pane"].contains(&pane)
                {`);
change(smoke, "                tokio::task::spawn_blocking(move || {\n                    if let Some(body) = body {", `                tokio::task::spawn_blocking(move || {
                    let wall = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
                    let started = std::time::Instant::now();
                    let output = if let Some(body) = body {`);
change(smoke, "                        command.output().unwrap()\n                    }\n                })\n            };", `                        command.output().unwrap()
                    };
                    if hot {
                        eprintln!("HOT_PROCESS {label} {wall} {} {}", started.elapsed().as_nanos(), output.status.code().unwrap_or(-1));
                        for line in String::from_utf8_lossy(&output.stderr).lines().filter(|line| line.starts_with("HOT_CHILD ")) {
                            eprintln!("{line}");
                        }
                    }
                    output
                })
            };`);
change(smoke, "        entry: bool,\n    }\n\n    #[cfg(unix)]\n    enum Statement", `        entry: bool, started: std::time::Instant, procedure: String,
    }

    #[cfg(unix)]
    enum Statement`);
change(smoke, "                        entry: fields.command_entry,", "                        entry: fields.command_entry, started: std::time::Instant::now(), procedure: fields.procedure,");
change(smoke, "        fn on_event(\n            &self,\n            event: &tracing::Event<'_>,", `        fn on_close(&self, id: tracing::Id, ctx: tracing_subscriber::layer::Context<'_, S>) {
            let span = ctx.span(&id).unwrap();
            if let Some(request) = span.extensions().get::<CommandRequest>()
                && let Some(command) = self.0.lock().unwrap().last()
                && matches!(command.command.as_str(), "task read" | "task list" | "task wait" | "team show" | "team show --operator" | "message write by name" | "message read")
            {
                let procedure = request.procedure.rsplit('/').next().unwrap_or("");
                if matches!(procedure, "Handshake" | "DiscoverMemberSeats" | "PrepareMemberCredential" | "ExchangeMemberCredential" | "PrepareFormationEntry" | "ExecuteFormationEntry" | "TeamMessage" | "ReadRunStatus") {
                    eprintln!("HOT_SERVER {} {} {}", command.command.replace(' ', "-"), procedure, request.started.elapsed().as_nanos());
                }
            }
        }

        fn on_event(
            &self,
            event: &tracing::Event<'_>,`);
change(smoke, '                match kind {\n                    Statement::Commit', `                if matches!(command.command.as_str(), "task read" | "task list" | "task wait" | "team show" | "team show --operator" | "message write by name" | "message read") {
                    eprintln!("HOT_SQL {} {} {} {}", command.command.replace(' ', "-"), if request_entry || member_auth { "entry" } else { "body" }, fields.elapsed_ns, fields.rows);
                }
                match kind {
                    Statement::Commit`);
change(smoke, "        statement: Option<Statement>,", "        statement: Option<Statement>, procedure: String, elapsed_ns: u64, rows: u64,");
change(smoke, '        fn record_str(&mut self, field: &tracing::field::Field, value: &str) {\n            if field.name() == "summary"', `        fn record_f64(&mut self, field: &tracing::field::Field, value: f64) {
            if field.name() == "elapsed_secs" { self.elapsed_ns = (value * 1e9).round() as u64; }
        }
        fn record_u64(&mut self, field: &tracing::field::Field, value: u64) {
            if field.name() == "rows_returned" { self.rows = value; }
        }
        fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
            if field.name() == "procedure" { self.procedure = value.to_owned(); }
            if field.name() == "summary"`);
change(smoke, '            start_count("message write by name");', '            let hot_send = std::time::Instant::now();\n            start_count("message write by name");');
change(smoke, "                let native: serde_json::Value = serde_json::from_slice(&notice).unwrap();",
  "                eprintln!(\"HOT_NOTICE native {}\", hot_send.elapsed().as_nanos());\n                let native: serde_json::Value = serde_json::from_slice(&notice).unwrap();");
change(smoke, "                print_count();\n                let text = String::from_utf8(read.stdout).unwrap();",
  "                print_count();\n                eprintln!(\"HOT_NOTICE read {}\", hot_send.elapsed().as_nanos());\n                let text = String::from_utf8(read.stdout).unwrap();");
change("apps/azami/src/formation_entry.rs",
  "            azami_cli::write_task_reports(&mut output, *result, json, language)?;",
  "            let _hot_render = super::HotRender::start();\n            azami_cli::write_task_reports(&mut output, *result, json, language)?;");
change(smoke, "rows: u64,", "rows: u64, sql_kind: &'static str,");
change(smoke, '            if field.name() == "summary" {\n                self.statement',
  `            if field.name() == "summary" {
                self.sql_kind = match value.split_whitespace().next() {
                    Some("SELECT") => "select",
                    Some("INSERT") => "insert",
                    Some("UPDATE") => "update",
                    Some("DELETE") => "delete",
                    Some("COMMIT") => "commit",
                    Some("ROLLBACK") => "rollback",
                    _ => "other",
                };
                self.statement`);
change(smoke, 'eprintln!("HOT_SQL {} {} {} {}", command.command.replace(\' \', "-"), if request_entry || member_auth { "entry" } else { "body" }, fields.elapsed_ns, fields.rows);',
  'eprintln!("HOT_SQL {} {} {} {} {}", command.command.replace(\' \', "-"), if request_entry || member_auth { "entry" } else { "body" }, fields.elapsed_ns, fields.rows, fields.sql_kind);');
