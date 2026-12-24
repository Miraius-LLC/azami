// Prepare the same PostgreSQL statements used by the Message handlers.
// Only execution summaries and plan-choice counts are written to evidence.
const [url, output] = Bun.argv.slice(2);
if (!url || !output || !/^postgres:\/\/[^/]+@127\.0\.0\.1:/.test(url)) {
  throw new Error("Usage: bun plans.ts LOOPBACK_DATABASE_URL OUTPUT_DIR");
}
const root = "packages/storage/src/ledger/";
const sent = await Bun.file(root + "messages/sent.rs").text();
const messages = await Bun.file(root + "messages.rs").text();
const notices = await Bun.file(root + "message_notices.rs").text();
function stringAfter(source: string, marker: string) {
  const start = source.indexOf(marker);
  if (start < 0) throw new Error("Missing SQL source: " + marker);
  const sql = source.slice(start + marker.length).match(/^\s*"([^"]*)"/s)?.[1];
  if (!sql) throw new Error("Missing SQL string: " + marker);
  return sql;
}
const constant = (source: string, name: string) => stringAfter(source, 'const ' + name + ': &str =');
function expand(sql: string, fields: Record<string, string>) {
  return sql.replace(/\{([A-Za-z_]+)\}/g, (_, key: string) => {
    if (!(key in fields)) throw new Error("Unresolved SQL interpolation: " + key);
    return fields[key];
  });
}
const legacyEvidence = expand(
  stringAfter(sent.slice(sent.indexOf("fn legacy_message_evidence_joins(")), "format!("),
  {legacy_receipt: constant(sent, "POSTGRES_LEGACY_RECEIPT")},
);
const compactEvents = expand(constant(sent, "POSTGRES_COMPACT_EVENTS"),
  {COMPACT_EVENT_FILTER: constant(sent, "COMPACT_EVENT_FILTER")});
const directWaiting = expand(
  stringAfter(notices.slice(notices.indexOf("fn direct_waiting_after_legacy_expiry")), "format!("),
  {delivery: "d", event_id: 'event_id COLLATE "C"'},
);
const undelivered = expand(
  stringAfter(sent.slice(sent.indexOf("    let candidates = if undelivered")), "format!("),
  {waiting: constant(sent, "WAITING"), notice_lookup: constant(sent, "LEGACY_NOTICE_LOOKUP")},
);
const sentStatement = stringAfter(sent.slice(sent.indexOf("    let selection =")), "\n    format!(");
const inbox = expand(
  stringAfter(messages.slice(messages.indexOf("    pub async fn message_inbox(")), "let sql = format!("),
  {MESSAGE_VIEW: constant(messages, "MESSAGE_VIEW")},
);
const statements = [
  {label: "inbox-latest", sql: inbox, types: "bigint,text,text,bigint,bigint,bigint", endpoint: "recipient", args: ":ms, :'team', :'member', 9223372036854775807, 9223372036854775807, 2"},
  {label: "inbox-history", sql: inbox, types: "bigint,text,text,bigint,bigint,bigint", endpoint: "recipient", args: ":ms, :'team', :'member', 9223372036854775807, 9223372036854775807, 21"},
  ...[false, true].map(unresolved => ({
    label: unresolved ? "sent-undelivered" : "sent-recent",
    types: "text,text,bigint",
    endpoint: "source",
    args: ":'team', :'member', :ms",
    sql: expand(sentStatement, {
      candidates: unresolved ? undelivered : constant(sent, "RECENT"),
      lookup: unresolved ? constant(sent, "POSTGRES_LOOKUP") : "azami_messages m",
      direct_waiting: directWaiting,
      LEGACY_INPUT_ADMITTED: constant(sent, "LEGACY_INPUT_ADMITTED"),
      legacy_evidence: legacyEvidence,
      compact_events: compactEvents,
      selection: unresolved
        ? stringAfter(sent, "    let selection = if undelivered {")
        : "SELECT classified.*, CAST(0 AS BIGINT) AS total FROM classified",
      LEGACY_EXPIRED_WAITING: constant(notices, "LEGACY_EXPIRED_WAITING"),
    }),
  })),
];
const samples = ["case\tindex\tplanning_ms\texecution_ms\treturned_rows\tgeneric_plans\tcustom_plans"];
for (const {label, sql, types, endpoint, args} of statements) {
  const commands = [
    "SET plan_cache_mode = auto;",
    `SELECT ${endpoint}_team AS team, ${endpoint}_member AS member
       FROM azami_messages WHERE source_operator IS NULL
       GROUP BY 1,2 ORDER BY count(*) DESC,1,2 LIMIT 1 \\gset`,
    "SELECT (extract(epoch FROM clock_timestamp()) * 1000)::bigint AS ms \\gset",
    `PREPARE sample (${types}) AS ${sql};`,
  ];
  for (let i = 0; i < 22; i++) {
    commands.push(`EXPLAIN (ANALYZE, TIMING OFF, SUMMARY ON, FORMAT JSON) EXECUTE sample (${args});`);
    commands.push("SELECT generic_plans, custom_plans FROM pg_prepared_statements WHERE name='sample';");
  }
  const psql = Bun.spawnSync([process.env.PSQL ?? "psql", "-XqAt", "-v", "ON_ERROR_STOP=1", url],
    {stdin: Buffer.from(commands.join("\n") + "\n"), stderr: "pipe"});
  if (psql.exitCode !== 0) {
    await Bun.write(output + "/plan-error.private", psql.stderr);
    throw new Error(label + " psql failed with exit " + psql.exitCode);
  }
  const plans = [...psql.stdout.toString().matchAll(/(\[\n[\s\S]*?\n\])\n(\d+)\|(\d+)/g)];
  if (plans.length !== 22) throw new Error(label + " returned wrong plan count");
  for (const [index, [, json, generic, custom]] of plans.entries()) {
    const plan = JSON.parse(json)[0];
    samples.push([label, index, plan["Planning Time"], plan["Execution Time"],
      plan.Plan["Actual Rows"], generic, custom].join("\t"));
  }
}
await Bun.write(output + "/plans.tsv", samples.join("\n") + "\n");
