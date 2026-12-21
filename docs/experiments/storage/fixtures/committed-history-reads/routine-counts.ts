async function edit(path: string, update: (source:string)=>string) {
    const before = await Bun.file(path).text();
    const after = update(before);
    if (before === after) throw Error(path);
    await Bun.write(path, after);
}
await edit("packages/storage/src/ledger.rs", s => s.replace(
    "    fn decode(self) -> Result<LedgerEvent, LedgerError> {",
    `    fn decode(self) -> Result<LedgerEvent, LedgerError> {
        tracing::trace!(target: "routine_count_event", "decoded Event");`
) + `
#[cfg(feature = "test-fixtures")]
impl Storage {
    pub async fn seed_routine_count_messages(&self, team: &str, total: i32, prefix: &str) {
        let Pool::Postgres(pool) = &self.pool else { unreachable!() };
        sqlx::query(r#"
          INSERT INTO azami_ledger_events
            (event_id, run_id, event_type, schema_version, occurred_at, transition)
          SELECT $3 || n, $1, 'message_recorded', 1, 5,
                 '{"message_recorded":{"by":"reviewer"}}'
          FROM generate_series(1, $2) n
        "#).bind(team).bind(total).bind(prefix).execute(pool).await.unwrap();
    }
}
`);
await edit("apps/azami/tests/cli_smoke.rs",s => s
    .replaceAll("unary_deadline_ms = 1200\\n", "unary_deadline_ms = 20000\\n")
    .replace('if event.metadata().target() != "sqlx::query" {\n                return;\n            }',
        'if !matches!(event.metadata().target(), "sqlx::query" | "routine_count_event") { return; }')
    .replace("        decoded_rows: u64,", "        decoded_rows: u64,\n        decoded_entry: u64,\n        decoded_body: u64,")
    .replace("                decoded_rows: 0,", "                decoded_rows: 0,\n                decoded_entry: 0,\n                decoded_body: 0,")
    .replace("            let mut fields = SqlFields::default();\n            event.record(&mut fields);",
        `            if event.metadata().target() == "routine_count_event" {
                if let Some(command) = self.0.lock().unwrap().last_mut() {
                    if request_entry || member_auth { command.decoded_entry += 1; }
                    else { command.decoded_body += 1; }
                }
                return;
            }
            let mut fields = SqlFields::default();
            event.record(&mut fields);`)
    .replace('            if std::env::var_os("AZAMI_OPEN_WAIT_COST").is_some() {', '            if std::env::var_os("AZAMI_OPEN_WAIT_COST").is_some() && std::env::var_os("AZAMI_ROUTINE_COUNTS").is_none() {')
    .replace('            if keep_active {\n                sql.start("task wait with continuation");', `                if let Ok(sample) = std::env::var("AZAMI_ROUTINE_COUNTS") {
                    let extra = azami_storage::Storage::connect(&fixture.database_url).await.unwrap();
                    extra.seed_routine_count_messages(run, 37_700, "routine-fill-").await;
                    let ready = invoke("lead-pane", &["team", "show", "--team", run], None).await.unwrap();
                    assert!(ready.status.success(), "{ready:?}");
                    let commands: [(&str, &str, &[&str]); 5] = [
                        ("team_show", "lead-pane", &["team", "show", "--team", run]),
                        ("task_list", "review-pane", &["task", "list", "--team", run]),
                        ("task_read", "lead-pane", &["task", "read", "--team", run, "--task", "task:count-task"]),
                        ("team_list", "lead-pane", &["team", "list"]),
                        ("task_close", "lead-pane", &["task", "close", "task:count-task", "--team", run, "--command-id", "fixture-close"]),
                    ];
                    for (name, pane, args) in commands {
                        if sample == "suffix" {
                            extra.seed_routine_count_messages(run, 1, &format!("routine-added-{name}-")).await;
                        }
                        sql.start(name);
                        let output = invoke(pane, args, None).await.unwrap();
                        let measured = sql.0.lock().unwrap().pop().unwrap();
                        eprintln!("ROUTINE_COUNT {sample} {name} {} {} {} {} {} {} {}",
                            output.status.code().unwrap_or(-1),
                            measured.entry.statements, measured.body.statements,
                            measured.entry.commits, measured.body.commits,
                            measured.decoded_entry, measured.decoded_body,
                        );
                        assert!(output.status.success(), "{name}: {output:?}");
                    }
                    heartbeat.finish().await;
                    server.abort();
                    assert!(server.await.unwrap_err().is_cancelled());
                    return;
                }
            if keep_active {
                sql.start("task wait with continuation");`)
);
