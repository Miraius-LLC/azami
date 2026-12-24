import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";

const roots = ["packages/storage/src", "packages/storage/migrations", "packages/storage/tests", "packages/storage/examples"];
const files = Bun.spawnSync(["git", "ls-files", ...roots]).stdout.toString().trim().split("\n");
const startsSql = /^(?:SELECT|WITH|INSERT|UPDATE|DELETE|CREATE|ALTER|DROP|PRAGMA|BEGIN|COMMIT|ROLLBACK|SAVEPOINT|RELEASE|SET|ANALYZE|VACUUM|EXPLAIN|LOCK|TRUNCATE|REINDEX|VALUES|GRANT|DO)\b/u;
const planner = /^(?:SELECT|WITH|INSERT|UPDATE|DELETE|VALUES)\b/u;
const compact = (sql: string) => sql.trim()
  .replace(/('(?:[^']|'')*'|"(?:[^"]|"")*")|\s+/gu, (token, quoted) => quoted ? token : " ")
  .replace(/;$/u, "");
const digest = (sql: string) => createHash("sha256").update(sql).digest("hex").slice(0, 16);

// Source locations are pinned to the revision being measured.
const prior = [
  ["ledger.rs", 2568, 2624, "reoffer RUNS"],
  ["ledger.rs", 5721, 5778, "prior explicit and directory histories"],
  ["ledger/recovery.rs", 184, 251, "prior earlier-window Task check"],
  ["ledger/recovery.rs", 308, 322, "prior deferred page"],
  ["ledger/cancellation.rs", 108, 124, "prior cancellation offer page"],
  ["ledger/enrolled_seats.rs", 20, 87, "prior legacy active seats"],
  ["ledger/enrolled_seats.rs", 93, 164, "prior binding history and candidate IDs"],
  ["ledger/messages/announcements.rs", 100, 148, "prior announcement candidates"],
  ["ledger/messages/direct.rs", 2319, 2319, "prior direct waiting"],
  ["ledger/messages/direct.rs", 1215, 1215, "prior direct claim"],
  ["ledger/messages/direct.rs", 2139, 2139, "prior moved-window outcome"],
  ["ledger/messages/sent.rs", 130, 169, "prior recent and undelivered variants"],
  ["workers.rs", 151, 232, "Node Team list under parallel investigation"],
] as const;

type Row = { id: string; source: string; line: number; kind: string; sql?: string; reason?: string };
const rows: Row[] = [];
function add(source: string, line: number, text: string, override?: string) {
  const sql = compact(text);
  if (!startsSql.test(sql)) return;
  const reason = prior.find(([name, low, high]) => source.endsWith("/" + name) && line >= low && line <= high)?.[3];
  const kind = override ?? (reason ? "prior-review"
    : source.includes("/migrations/") ? "migration"
    : /(?:\/(?:tests|examples)(?:\/|\.rs$)|_tests\.rs$|\/test_fixtures\.rs$)/u.test(source) ? "test-fixture"
    : /\{[^}]*\}|\.\.\.$/u.test(sql) ? "template"
    : /\b(?:sqlite_(?:temp_)?schema|INDEXED BY|NOT GLOB|main\.)\b|\?\d*|\b(?:julianday|sqlite_version|json_extract|json_each|last_insert_rowid|strftime|json_type|unixepoch|randomblob)\s*\(/iu.test(sql) ? "sqlite"
    : /(?:\b(?:WHERE|AND|OR|IN)|[(,])$/u.test(sql) ? "fragment"
    : planner.test(sql) ? "plan-probe"
    : "control-or-schema");
  rows.push({ id: digest(sql), source, line, kind, sql, reason });
}
for (const source of files) {
  const code = readFileSync(source, "utf8");
  const lineAt = (offset: number) => 1 + code.slice(0, offset).split("\n").length - 1;
  if (source.endsWith(".sql")) {
    // Also list DML inside migration functions and triggers, while leaving
    // each original migration the canonical statement text.
    for (const match of code.matchAll(/^[ \t]*(?:CREATE|ALTER|DROP|PRAGMA|INSERT|UPDATE|DELETE|SELECT|GRANT|BEGIN|COMMIT|DO|EXECUTE)\b[^\n]*/gmu))
      add(source, lineAt(match.index), match[0]);
    continue;
  }
  if (!source.endsWith(".rs")) continue;
  const tokens = /\/\/[^\n]*|\/\*[\s\S]*?\*\/|r(#+)?"([\s\S]*?)"\1|"(?:[^"\\]|\\[\s\S])*"|b?'(?:[^'\\\n]|\\.)'/gu;
  for (const token of code.matchAll(tokens)) {
    if (token[0].startsWith("r")) {
      add(source, lineAt(token.index), token[2]);
    } else if (token[0].startsWith('"')) {
      const unescape = (literal: string) => literal.slice(1, -1)
        .replace(/\\\n\s*/gu, "").replace(/\\(["\\nrt])/gu, (_, value: string) =>
          ({ n: "\n", r: "\r", t: "\t" } as Record<string, string>)[value] ?? value);
      add(source, lineAt(token.index), unescape(token[0]));
    }
  }
  for (const site of code.matchAll(/\b(?:QueryBuilder(?:\s*::\s*<[^>]+>)?::new|sqlx::(?:query|query_as|query_scalar|raw_sql)(?:\s*::\s*<[^>]+>)?\s*\(\s*(?:sqlx::AssertSqlSafe\s*\()?)(?!["'])(?=[A-Z_a-z&*])/gu)) {
    const expression = code.slice(site.index, site.index + 130).split("\n").join(" ").replace(/\s+/gu, " ");
    const fullLine = lineAt(site.index);
    const reason = expression.includes("format!") ? "runtime formatting"
      : expression.includes("QueryBuilder") ? "builder expansion"
      : "named statement or wrapper";
    rows.push({ id: digest(source + ":" + fullLine + expression), source, line: fullLine, kind: "indirect-call", reason });
  }
}

const base = "packages/storage/src/ledger";
const candidate = (path: string, line: number, sql: string) => add(path, line, sql, "plan-probe");
const exact = (path: string, line: number) => {
  const row = rows.find((entry) => entry.source === path && entry.line === line && entry.sql);
  if (!row?.sql) throw new Error("Inventory source moved: " + path + ":" + line);
  return row.sql;
};
const messages = base + "/messages.rs";
const messageBatch = exact(messages, 1646);
for (const line of [1801, 1827, 1841])
  candidate(messages, line, exact(messages, line).replace("{MESSAGE_SWEEP_BATCH}", messageBatch));
const shortMatch = exact(messages, 1583).replace("{suffix_filter}", "substring(command_id from 15) !~ '[^0-9a-f]'");
candidate(messages, 1605, exact(messages, 1605).replace("{matches}", shortMatch.replace("{low}", "$1").replace("{high}", "$2")));
candidate(messages, 1627, exact(messages, 1627)
  .replace("{matches}", shortMatch.replace("{low}", "$2").replace("{high}", "$3"))
  .replace("{MESSAGE_VIEW}", exact(messages, 1571)));
const report = base + "/report_content.rs";
for (const line of [175, 179]) candidate(report, line, exact(report, line).replace("{BATCH}", exact(report, 169)));
const direct = base + "/messages/direct.rs";
candidate(direct, 1997, exact(direct, 1997).replace("{}", messageBatch));
const ids = exact(direct, 631).replace("{MOVABLE}", readFileSync(direct, "utf8").match(/const MOVABLE: &str = "([^"]+)"/u)![1]);
for (const line of [637, 649]) candidate(direct, line, exact(direct, line).replace("{ids}", ids));
const notices = base + "/message_notices.rs";
for (const table of ["azami_message_notices", "azami_continuation_notices"])
  candidate(notices, 921, exact(notices, 921).replace("{table}", table));
const ledger = base + ".rs";
const range = exact(ledger, 5909) + " {projection} AS transition, actor_kind, actor_operator_id FROM azami_ledger_events WHERE run_id = $1 AND {predicate} ORDER BY sequence";
candidate(ledger, 5921, range.replace("{projection}", "transition").replace("{predicate}", "sequence >= $2 AND sequence <= $3"));
candidate(ledger, 5925, range.replace("{projection}", "CASE WHEN sequence = $2 THEN '' ELSE transition END")
  .replace("{predicate}", "sequence >= COALESCE((SELECT sequence FROM azami_ledger_events WHERE run_id = $1 AND sequence = $2), $3)"));

const enrolled = base + "/enrolled_seats.rs";
const parts = (source: string, name: string) => readFileSync(source, "utf8")
  .split("macro_rules! " + name)[1]!.split("pub(super) async")[0]!;
for (const [name, line] of [["current_seats", 440], ["current_seats_with_placement", 453]] as const) {
  const invocation = new RegExp(name + String.raw`!\(\s*"([^"]+)"`, "gu");
  for (const predicate of readFileSync(enrolled, "utf8").matchAll(invocation)) {
    candidate(enrolled, line, exact(enrolled, line) + " " + predicate[1]);
  }
}
const embedded = (source: string, macro: string, line: number, fragment: string) => {
  const pieces = [...parts(source, macro).split("let encoded")[0]!.matchAll(/"([^"]+)"/gu)]
    .map((match) => match[1]);
  candidate(source, line, pieces[0] + fragment + pieces[1]);
};
embedded(messages, "collision_sql", 686, "SELECT jsonb_array_elements_text($1::text::jsonb)");
embedded(direct, "retired_sql", 822, "SELECT jsonb_array_elements_text($1::text::jsonb)");
const pgClock = readFileSync(ledger,"utf8").match(/POSTGRES_DATABASE_TIME: &str =\s*"([^"]+)"/u)![1];
candidate(direct, 736, exact(direct, 736).replace("{clock}", pgClock));
const unmarked = readFileSync(direct,"utf8").match(/const UNMARKED: &str =\s*"([^"]+)"/u)![1];
for (const line of [1453, 1467]) candidate(direct, line, exact(direct, line).replace("{UNMARKED}", unmarked));
const discovery = exact(ledger, 5724);
const ledgerSource = readFileSync(ledger, "utf8");
for (const [name, line] of [
  ["READ_CURRENT_BINDING_HISTORIES", 5741], ["READ_PLACEMENT_EVENT", 5746], ["READ_MESSAGE_TEAM_START", 5748],
] as const) {
  const filter = ledgerSource.slice(ledgerSource.indexOf("const " + name)).match(/"([^"]+)"/u)?.[1];
  if (!filter) throw new Error("Missing discovery filter " + name);
  candidate(ledger, line, discovery + " " + filter + " ORDER BY run_id, sequence" + (line === 5748 ? " LIMIT 1" : ""));
}
const attempts = "packages/storage/src/code_enrollment/db.rs";
for (const [line, predicate] of [[282, "origin = $1 AND id = $2"], [283, "origin = $1 AND start_id = $2"], [296, "code_index = $1"]] as const)
  candidate(attempts, line, exact(attempts, 26) + " " + predicate);
const memberEntry = base + "/member_entry.rs";
candidate(memberEntry, 1306, exact(memberEntry, 1306).replaceAll("{key}", 'assignment_id COLLATE "C"')
  .replace("{suffix_filter}", "substring(assignment_id from 13) !~ '[^0-9a-f]'"));
candidate(enrolled, 239, exact(enrolled, 239) + " " + exact(enrolled, 257)
  + ") SELECT DISTINCT requested.node_id, requested.pane_id FROM requested JOIN azami_delivery_seats USING (node_id, pane_id)");
const registered = base + "/messages/announcements.rs";
candidate(registered, 201, exact(registered, 201) + " " + exact(registered, 217) + ")");
const registry = "packages/storage/src/workers.rs";
for (const count of [1, 8, 32])
  candidate(registry, 373, exact(registry, 373) + Array.from({ length: count }, (_, i) => "$" + (i + 1)).join(", ") + ")");
const managed = base + "/managed_restart.rs";
const holdParts = [...parts(managed, "hold_filter").split("pub(super) async")[0]!.matchAll(/"([^"]+)"/gu)]
  .map((match) => match[1]);
candidate(managed, 501, exact(managed, 501) + holdParts[0] + "$2" + holdParts[1] + "$3" + holdParts[2]);
for (const row of rows.sort((a, b) => a.source.localeCompare(b.source) || a.line - b.line))
  console.log(JSON.stringify(row));
