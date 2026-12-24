import { SQL } from "bun";
import { readFileSync } from "node:fs";

type Row = { id: string; source: string; line: number; kind: string; sql?: string };
const [inventory, fromArg = "0", countArg = "999", mode = "survey"] = Bun.argv.slice(2);
const url = new URL(Bun.env.AZAMI_LATENCY_DATABASE ?? "invalid:");
if (url.hostname !== "127.0.0.1" || url.pathname !== "/latency_restored")
  throw new Error("A disposable loopback restoration is required.");
const db = new SQL(url.toString(), { max: 1, prepare: false });
const query = (sql: string) => db.unsafe(sql);
const rows = readFileSync(inventory, "utf8").trim().split("\n").map((line) => JSON.parse(line) as Row);
const work = new Map<string, Row>();
for (const row of rows) {
  if (row.kind !== "plan-probe" || !row.sql) continue;
  work.set(row.id, row);
}
const all = [...work.values()];
if (mode === "names") {
  for (const [index, row] of all.entries())
    console.log([index, row.id, row.source, row.line, row.sql].join("\t"));
  process.exit(0);
}
const requested = Bun.env.AZAMI_LATENCY_IDS?.split(",").filter(Boolean);
const jobs = all.slice(Number(fromArg), Number(fromArg) + Number(countArg))
  .filter((row) => !requested || requested.includes(row.id));
const quoted = (value: unknown) => value == null ? "NULL"
  : "'" + String(typeof value === "object" ? JSON.stringify(value) : value).replaceAll("'", "''") + "'";
const supported = new Map<string, Record<string, unknown>>();
const now = Date.now();
const relationNames = (sql: string) =>
  [...new Set([...sql.matchAll(/\b(?:FROM|JOIN|INTO|UPDATE)\s+(azami_[a-z0-9_]+|_sqlx_migrations)\b/gi)]
    .map((match) => match[1]!))];
const keyDefault = ["azami_delivery_seats", "azami_ledger_events", "azami_messages", "azami_direct_deliveries",
  "azami_worker_registrations", "azami_ledger_command_results"];
const nodeIds: string[] = [];
const generatedKey = "latency-diagnostic-key";
const generatedDigest = "decode(repeat('91',32),'hex')";
function bindFields(sql: string) {
  const names = new Map<number, string>();
  for (const match of sql.matchAll(/(?:\b(\w+)\s*(?:=|>=|<=|<|>|!=|<>|LIKE)\s*\$(\d+)|\$(\d+)\s*(?:=|>=|<=|<|>|!=|<>)\s*(?:\w+\.)?(\w+))/gi))
    names.set(Number(match[2] ?? match[3]), (match[1] ?? match[4])!.toLowerCase());
  const insert = sql.match(/INSERT\s+INTO\s+(\w+)\s*\(([^)]+)\)\s*VALUES\s*\(([^)]+)\)/i);
  if (insert) {
    const cols = insert[2]!.split(",").map((col) => col.trim());
    insert[3]!.split(",").forEach((value, index) => {
      const param = value.trim().match(/^\$(\d+)/);
      if (param && cols[index]) names.set(Number(param[1]), cols[index]!);
    });
  }
  return names;
}
function valuesFor(sql: string, types: string[]) {
  const fields = bindFields(sql);
  const relations = relationNames(sql);
  return types.map((type, offset) => {
    const i = offset + 1;
    const name = fields.get(i) ?? "";
    const options = [...relations, ...keyDefault].map((table) => supported.get(table) ?? {});
    const analog = ({ run_id: "team_id", team_id: "run_id", source_team: "team_id",
      recipient_team: "team_id", recipient_member: "member_id", source_member: "member_id" } as Record<string, string>)[name];
    const known = options.map((row) => row[name] ?? (analog ? row[analog] : undefined)).find((value) => value != null);
    if (i === 1 && /^WITH requested\(node_id, pane_id\)/i.test(sql)) {
      const seat = supported.get("azami_delivery_seats");
      if (seat) return quoted([[seat.node_id, seat.pane_id]]);
    }
    if (i === 1 && /^WITH tracked\(id\)/i.test(sql)) {
      const placement = supported.get("azami_delivery_seats")?.placement_event_id;
      if (placement) return quoted([placement]);
    }
    if (i === 1 && /^WITH proposed\(id\)/i.test(sql)) {
      const command = supported.get("azami_messages")?.command_id;
      if (command) return quoted([command]);
    }
    if (/^SELECT node_id, display_name FROM azami_worker_registrations\b/i.test(sql) && nodeIds.length)
      return quoted(nodeIds[offset % nodeIds.length]);
    const reference = (column: string, prefix: string, low: number, high: number) => {
      if (i !== low && i !== high) return undefined;
      const id = supported.get(column === "assignment_id" ? "azami_ledger_events" : "azami_messages")?.[column];
      if (typeof id !== "string" || !id.startsWith(prefix)) return undefined;
      const start = id.slice(0, prefix.length + 8);
      return quoted(i === low ? start : start + "g");
    };
    if (/length\(assignment_id\) = 44/.test(sql)) {
      const edge = reference("assignment_id", "task:assign-", 1, 2);
      if (edge) return edge;
    }
    if (/length\(command_id\) = 78/.test(sql)) {
      const edge = reference("command_id", "message-write-", sql.startsWith("WITH") ? 2 : 1, sql.startsWith("WITH") ? 3 : 2);
      if (edge) return edge;
    }
    if (type === "boolean") return name === "revoked" ? "FALSE" : "TRUE";
    if (/^(?:smallint|integer|bigint|numeric|oid|double precision|real)$/.test(type)) {
      if (new RegExp("\\bOFFSET \\$" + i + "\\b", "i").test(sql)) return "0";
      if (new RegExp("\\bLIMIT \\$" + i + "\\b", "i").test(sql)) return "32";
      if (/^INSERT INTO azami_ledger_events\b/i.test(sql) && name === "schema_version") return "1";
      if (/^(?:sequence|event_sequence|after_sequence)$/.test(name) &&
          new RegExp("\\bsequence\\s*>\\s*\\$" + i + "\\b").test(sql)) return "0";
      if (/^(?:expire|ended|updated|accepted|deadline|created|outcome|occurred|now).*ms$/.test(name)) return String(now);
      return typeof known === "number" && Number.isFinite(known) ? String(known) : "1";
    }
    if (type.endsWith("[]")) return "ARRAY[]::" + type;
    if (type === "bytea") {
      if (/^INSERT INTO (?:azami_worker_registrations|azami_enrollment_digests)\b/i.test(sql) && /^(?:worker_digest|digest)$/u.test(name)) return generatedDigest;
      return typeof known === "string" && known.startsWith("\\x") ? quoted(known) : "decode(repeat('00',32),'hex')";
    }
    if (/jsonb?_array_elements(?:_text)?\(\$\d+|jsonb?_array_elements(?:_text)?\(CAST\(\$\d+/i.test(sql)
        && new RegExp("array_elements(?:_text)?\\((?:CAST\\()?\\$" + i + "\\b", "i").test(sql)) return "'[]'";
    if (/\breadable_events\b/.test(name) || /pg_stat_statements/.test(sql)) return "'[]'";
    if (/^INSERT INTO azami_ledger_readers\b/i.test(sql) && i === 2) return "'[]'";
    if (/\bset_config\(/.test(sql)) return "'100ms'";
    if (type === "jsonb" || type === "json") return quoted(known ?? {});
    if (type.includes("timestamp")) return "CURRENT_TIMESTAMP";
    if (type === "uuid") return "'00000000-0000-0000-0000-000000000000'";
    if (/^INSERT INTO/i.test(sql) && /^(?:id|credential_id|code_index|event_id|command_id|delivery_id)$/u.test(name))
      return quoted(generatedKey);
    return quoted(known ?? (name.includes("state") ? "waiting" : name.includes("event_type") ? "delivery_registered" : generatedKey));
  });
}
let i = 0;
function errorCode(error: unknown) {
  const e = error as { errno?: string; code?: string };
  return e.errno ?? e.code ?? "fixture_error";
}
try {
  await query("SET statement_timeout = '750ms'");
  await query("SET lock_timeout = '200ms'");
  const version = await query("SELECT current_setting('server_version_num') AS version, (SELECT count(*) FROM pg_stats WHERE tablename = 'azami_ledger_events') AS stats");
  if (!/^19\d{4}$/.test(version[0].version) || Number(version[0].stats) === 0) throw new Error("Expected analyzed PostgreSQL 19");
  for (const node of await query("SELECT node_id FROM azami_worker_registrations WHERE NOT revoked AND worker_digest IS NOT NULL ORDER BY node_id LIMIT 32"))
    nodeIds.push(node.node_id);
  for (const table of new Set([...keyDefault, ...jobs.flatMap((row) => relationNames(row.sql!))])) {
    const primary = ({
      azami_ledger_events: " WHERE assignment_id IS NOT NULL ORDER BY sequence DESC",
      azami_messages: " WHERE command_id LIKE 'message-write-%' ORDER BY sequence DESC",
      azami_ledger_command_results: " ORDER BY last_sequence DESC",
    } as Record<string, string>)[table] ?? "";
    const [row] = await query("SELECT to_jsonb(t) AS row FROM " + table + " t" + primary + " LIMIT 1").catch(() => []);
    if (row?.row) supported.set(table, typeof row.row === "string" ? JSON.parse(row.row) : row.row);
  }
  const started = performance.now();
  for (const row of jobs) {
    if (performance.now() - started > 105_000) break;
    i++;
    const sql = row.sql!;
    try {
      // SQLx supplies a typed bind where an uncast optional PostgreSQL
      // predicate would otherwise fail to infer its input type.
      const qualified = sql.replace(/(\$\d+)(?= IS NULL OR (?:\w+\.)?(?:origin|team_id|run_id|node_id|member_id)\s*=)/g, "$1::text");
      await query("PREPARE probe AS " + qualified);
      const [prepared] = await query("SELECT to_json(parameter_types)::text AS types FROM pg_prepared_statements WHERE name='probe'");
      const types = JSON.parse(prepared.types) as string[];
      const args = valuesFor(sql, types);
      const call = "EXPLAIN (ANALYZE, BUFFERS, WAL, FORMAT JSON) EXECUTE probe" + (types.length ? "(" + args.join(",") + ")" : "");
      // A CTE which writes also needs rollback. A read-only plan must report an
      // error rather than silently being measured on modified data.
      const writes = /\b(?:INSERT INTO|UPDATE azami_|DELETE FROM|FOR UPDATE)\b/i.test(sql);
      const settings = !types.length ? ["force_generic_plan"] : i % 2 === 0
        ? ["force_generic_plan", "force_custom_plan", "auto"] : ["force_custom_plan", "force_generic_plan", "auto"];
      const N = mode === "trial" ? 21 : 2;
      for (const config of settings) {
        await query("SET plan_cache_mode = " + config);
        for (let step = 0; step < N; step++) {
          if (writes) await query("BEGIN");
          try {
            const start = performance.now();
            const [sample] = await query(call);
            const wall = performance.now() - start;
            const parsed = sample["QUERY PLAN"];
            const [plan] = typeof parsed === "string" ? JSON.parse(parsed) : parsed;
            let counters: Record<string, string> | undefined;
            if (config === "auto") {
              [counters] = await query("SELECT generic_plans::text AS generic, custom_plans::text AS custom FROM pg_prepared_statements WHERE name='probe'");
            }
            const root = plan.Plan;
            const maxLoops = (node: any): number => Math.max(node["Actual Loops"] ?? 0,
              ...(node.Plans ?? []).map(maxLoops));
            console.log(JSON.stringify({ id: row.id, mode: config, step, exit: 0, write_rollback: writes, wall_ms: wall,
              plan_ms: plan["Planning Time"], exec_ms: plan["Execution Time"], plan_node: root["Node Type"], rows: root["Actual Rows"],
              hits: root["Shared Hit Blocks"] ?? 0, reads: root["Shared Read Blocks"] ?? 0,
              max_loops: maxLoops(root), wal_bytes: root["WAL Bytes"] ?? 0,
              ...(counters ?? {}) }));
          } catch (error) {
            console.log(JSON.stringify({ id: row.id, mode: config, step, exit: 1, code: errorCode(error) }));
            break;
          } finally {
            if (writes) await query("ROLLBACK");
          }
        }
        await query("DEALLOCATE probe");
        await query("PREPARE probe AS " + qualified);
      }
    } catch (error) {
      console.log(JSON.stringify({ id: row.id, mode: "prepare", exit: 1, code: errorCode(error) }));
    } finally {
      await query("DEALLOCATE ALL");
    }
  }
  console.error(JSON.stringify({ attempted: i, requested: jobs.length }));
  if (i !== jobs.length) process.exitCode = 2;
} finally {
  await db.close();
}
