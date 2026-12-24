// Apply only in a disposable worktree of the surveyed revision.
const path = "apps/azami/tests/cli_smoke.rs";
let source = await Bun.file(path).text();
function insert(marker: string, text: string) {
  if (source.split(marker).length !== 2) throw new Error("Fixture marker moved: " + marker);
  source = source.replace(marker, text + marker);
}
insert('        if addition == Addition::Messages {\n            let args = ["member", "list", run];',
  await Bun.file(import.meta.dir + "/writes.rs.inc").text());
const fixture = source.indexOf("    async fn run_member_report_contract(");
const cli = source.indexOf("let mut command = fixture.directory.azami();", fixture);
if (fixture < 0 || cli < 0) throw new Error("Seated CLI fixture moved");
source = source.slice(0, cli) + source.slice(cli).replace(
  "let mut command = fixture.directory.azami();",
  `let mut command = std::env::var_os("AZAMI_SURVEY_CLI").map_or_else(
                    || fixture.directory.azami(),
                    |binary| fixture.directory.azami_at(std::path::Path::new(&binary)),
                );`,
);
source = source.replace('    impl SqlExchanges {\n', `    impl SqlExchanges {
        fn survey_counts(&self, label: &str) {
            let rows = self.0.lock().unwrap();
            let Some(count) = rows.last() else { return };
            println!("sql\\t{label}\\t{}\\t{}\\t{}\\t{}\\t{}", count.rpcs,
                count.entry.statements + count.body.statements + 2 * (count.entry.commits + count.body.commits),
                count.decoded_rows, count.survey_rpc_ns, count.survey_sql_ns);
        }
`);
source = source.replace("        command: String,\n        rpcs: usize,",
  "        command: String,\n        survey_rpc_ns: u128,\n        survey_sql_ns: u128,\n        rpcs: usize,");
source = source.replace("                command: command.into(),\n                rpcs: 0,",
  "                command: command.into(),\n                survey_rpc_ns: 0,\n                survey_sql_ns: 0,\n                rpcs: 0,");
source = source.replace("entry: fields.command_entry,\n                    });",
  "entry: fields.command_entry,\n                        survey_started: std::time::Instant::now(),\n                    });");
source = source.replace("    struct CommandRequest {\n        entry: bool,",
  "    struct CommandRequest {\n        entry: bool,\n        survey_started: std::time::Instant,");
insert("        fn on_event(\n            &self,\n            event: &tracing::Event<'_>,",
  `        fn on_close(&self, id: tracing::Id, ctx: tracing_subscriber::layer::Context<'_, S>) {
            if let Some(span) = ctx.span(&id)
                && let Some(request) = span.extensions().get::<CommandRequest>()
                && let Some(count) = self.0.lock().unwrap().last_mut()
            {
                count.survey_rpc_ns += request.survey_started.elapsed().as_nanos();
            }
        }

`);
source = source.replace("                if fields.history_range {\n                    command.decoded_rows",
  "                command.survey_sql_ns += fields.survey_sql_ns;\n                if fields.history_range {\n                    command.decoded_rows");
source = source.replace("    struct SqlFields {\n        worker_heartbeat: bool,",
  "    struct SqlFields {\n        survey_sql_ns: u128,\n        worker_heartbeat: bool,");
insert('        fn record_u64(&mut self, field: &tracing::field::Field, value: u64) {\n            if field.name() == "rows_returned"',
  `        fn record_f64(&mut self, field: &tracing::field::Field, value: f64) {
            if field.name() == "elapsed_secs" {
                self.survey_sql_ns = std::time::Duration::from_secs_f64(value).as_nanos();
            }
        }

`);
await Bun.write(path, source);
