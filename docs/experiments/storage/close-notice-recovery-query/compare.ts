import { Database } from "bun:sqlite";
import { SQL } from "bun";

const sourcePath = "packages/storage/src/ledger/messages/direct.rs";
const baseline = "459e17b47bbbe86cdb3d35352932fc0a03eeea36";
const oldSource = Bun.spawnSync(["git", "show", `${baseline}:${sourcePath}`]);
if (oldSource.exitCode !== 0) throw new Error(oldSource.stderr.toString());
const candidate = await Bun.file(sourcePath).text();
const variants = { control: oldSource.stdout.toString(), before: oldSource.stdout.toString(), after: candidate };
const reportRetention = 30 * 24 * 60 * 60 * 1_000;
const now = 1_000_000;

function queryValues(scope: string) {
  return ["'target-node'", scope === "pane" ? "'active-pane'" : "NULL", now,
    scope === "pane" ? "'active-window'" : "NULL", now - reportRetention,
    "non-delivery:".length + 1, "'codex_thread_missing'", "'input_expired'"];
}

function query(source: string, postgres: boolean, control: boolean) {
  const statement = source.slice(source.indexOf("fn waiting_statement("))
    .match(/"SELECT d\.delivery_id,[\s\S]*?d\.delivery_id"/)?.[0].slice(1, -1);
  if (!statement) throw new Error("Waiting statement not found");
  const original = postgres
    ? `LATERAL (SELECT delivery_id, team_id, member_id, kind, input_unknown, state, started_ms, offer_route, reason, outcome_ms
        FROM azami_direct_deliveries WHERE delivery_id =
            CASE WHEN d.kind = 'non_delivery' THEN substr(d.delivery_id, $6) END
        OFFSET 0) original ON TRUE`
    : "azami_direct_deliveries original ON original.delivery_id = CASE WHEN d.kind = 'non_delivery' THEN substr(d.delivery_id, $6) END";
  const event = postgres ? 'event_id COLLATE "C"' : "event_id";
  const replacements = {
    original,
    direct_waiting: `original.state = 'waiting' AND original.offer_route IS NULL AND original.started_ms IS NULL
      AND original.input_unknown = 0 AND NOT EXISTS (SELECT 1 FROM azami_ledger_events
      WHERE run_id = original.team_id AND causation_id = original.delivery_id
        AND ${event} >= 'message-notice-offer:' || original.delivery_id || ':'
        AND ${event} < 'message-notice-offer:' || original.delivery_id || ';')`,
    retention_ms: reportRetention,
    target: postgres ? "(m.intent::jsonb)" : "m.intent",
    CLOSING_NOTICE_COMMAND_PREFIX: "team-close-notice:",
    notice_deadline_ms: 300_000,
  };
  return (control ? statement.replace("WHERE n.node_id = $1", "WHERE n.node_id = $1 AND n.state = 'pending'") : statement)
    .replace(/\{(\w+)\}/g, (_, key: keyof typeof replacements) => {
      if (!(key in replacements)) throw new Error(`Unrecognized interpolation ${key}`);
      return String(replacements[key]);
    });
}

async function fixture(execute: (sql: string) => Promise<unknown>, count: number, postgres: boolean) {
  await execute(`CREATE TEMP TABLE fixture AS
    WITH RECURSIVE nums(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM nums WHERE i < ${count + 3})
    SELECT i, CASE WHEN i IN (2, 3) THEN 'team-close-notice:' ELSE 'message-write-' END || i AS command,
       CASE WHEN i = 1 THEN 'active' ELSE 'former-' || i END AS team,
       CASE WHEN i % 2 = 0 OR i <= 3 THEN 'target-node' ELSE 'other-node' END AS node,
       CASE WHEN i <= 2 THEN ${now - 1} ELSE 100 END AS accepted FROM nums`);
  await execute(`INSERT INTO azami_ledger_events (sequence, event_id, run_id, event_type, schema_version, occurred_at, transition)
    SELECT i, 'event-' || i, team, 'message_recorded', 1, accepted, '{}' FROM fixture`);
  await execute(`INSERT INTO azami_ledger_command_results (command_id, run_id, first_sequence, last_sequence)
    SELECT command, team, i, i FROM fixture`);
  await execute(`INSERT INTO azami_messages (sequence, command_id, source_team, source_member, recipient_team, recipient_member,
     accepted_ms, expires_ms, schema_version, intent, source_operator)
    SELECT i, command, CASE WHEN i % 2 = 0 OR i IN (2, 3) THEN '' ELSE 'source' END,
     CASE WHEN i % 2 = 0 OR i IN (2, 3) THEN '' ELSE 'sender' END,
     team, 'member', accepted, ${now + 1_000_000} , 1,
     CASE WHEN i IN (2, 3) THEN '{"pane_id":"active-pane","window_id":"active-window","session_id":"original","placement_event_id":"original-placement"}' ELSE '{}' END,
     CASE WHEN i % 2 = 0 OR i IN (2, 3) THEN 'operator' ELSE NULL END FROM fixture`);
  await execute(`INSERT INTO azami_message_bodies (sequence, body) SELECT i, ${postgres ? "decode('626f6479', 'hex')" : "x'626f6479'"} FROM fixture`);
  await execute(`INSERT INTO azami_message_notices (command_id, delivery_id, team_id, member_id, node_id, deadline_ms, state)
    SELECT command, 'delivery:message:' || command, team, 'member', node, accepted + 300000,
     CASE WHEN i <= 2 OR i % 2 = 0 THEN 'suppressed' ELSE 'expired' END FROM fixture`);
  await execute(`INSERT INTO azami_direct_deliveries (delivery_id, kind, team_id, member_id, message_sequence, state, offer_route)
    SELECT 'delivery:message:' || command, 'message', team, 'member', i,
     CASE WHEN i <= 3 THEN 'waiting' ELSE 'handed_off' END,
     CASE WHEN i <= 3 THEN 'direct' ELSE NULL END FROM fixture`);
  await execute(`INSERT INTO azami_delivery_seats (team_id,member_id,node_id,pane_id,session_id,placement_event_id,window_id)
    VALUES ('active','member','target-node','active-pane','original','current-placement','active-window')`);
}

const [backend, sizeText, cohort, output] = Bun.argv.slice(2);
if (!backend || !sizeText || !output || !["sqlite", "postgres"].includes(backend)
  || !["ordinary", "recovery"].includes(cohort)) throw new Error("Usage: compare.ts BACKEND HISTORY_ROWS COHORT OUTPUT_PREFIX");
const history = Number(sizeText);
if (!Number.isSafeInteger(history) || history < 0) throw new Error("Invalid history size");
const postgres = backend === "postgres";
const url = process.env.AZAMI_CLOSE_QUERY_FIXTURE;
if (postgres && (!url || new URL(url).hostname !== "127.0.0.1")) throw new Error("Use a loopback disposable PostgreSQL instance");
const client = postgres ? new SQL(url!, { max: 1 }) : null;
const local = postgres ? null : new Database(":memory:");
const schema = `close_query_trial_${process.pid}`;
const execute = async (statement: string) => {
  if (client) return await client.unsafe(statement).simple();
  local!.exec(statement);
};

try {
  if (client) {
    await execute(`CREATE SCHEMA ${schema}`);
    await execute(`SET search_path TO ${schema}, public`);
  } else {
    local!.exec("PRAGMA foreign_keys=ON");
  }
  await execute(await Bun.file(`packages/storage/migrations/${backend}/0001_v003_baseline.sql`).text());
  await fixture(execute, history, postgres);
  if (cohort === "ordinary") {
    await execute("UPDATE azami_message_notices SET deadline_ms = 300100 WHERE command_id = 'team-close-notice:2'");
    await execute("UPDATE azami_messages SET accepted_ms = 100 WHERE command_id = 'team-close-notice:2'");
  }
  await execute(client ? `ANALYZE azami_messages, azami_message_notices, azami_direct_deliveries, azami_delivery_seats, azami_ledger_events` : "ANALYZE");
  const evidence: Record<string, unknown> = {};
  const samples = ["scope\tcomparison\tpair\torder\tfirst_ms\tsecond_ms"];
  for (const scope of ["node", "pane"]) {
    const values = queryValues(scope);
    const bound = Object.fromEntries(Object.entries(variants).map(([name, source]) =>
      [name, query(source, postgres, name === "control")]));
    const statements = Object.fromEntries(Object.entries(bound).map(([name, sql]) =>
      [name, sql.replace(/\$([1-8])/g, (_, key) => String(values[Number(key) - 1]))]));
    const prepared = local ? Object.fromEntries(Object.entries(statements).map(([name, sql]) =>
      [name, local.prepare(sql)])) : undefined;
    const plans: Record<string, unknown> = {};
    const read = async (name: string) => client
      ? await client.unsafe(statements[name])
      : prepared![name].all();
    const time = async (name: string) => {
      if (client) {
        const rows = await client.unsafe(`EXPLAIN (ANALYZE, BUFFERS, TIMING OFF, FORMAT JSON) ${statements[name]}`);
        const plan = rows[0]["QUERY PLAN"][0];
        plans[name] ??= plan;
        return Number(plan["Execution Time"]);
      }
      const start = performance.now();
      prepared![name].all();
      return performance.now() - start;
    };
    const ids = (await read("before")).map((row) => row.delivery_id);
    const expected = cohort === "recovery"
      ? ["delivery:message:message-write-1", "delivery:message:team-close-notice:2"]
      : ["delivery:message:message-write-1"];
    if (JSON.stringify(ids) !== JSON.stringify(expected)
      || JSON.stringify(await read("before")) !== JSON.stringify(await read("after"))) {
      throw new Error(`Mismatched results for ${scope}: ${JSON.stringify(ids)}`);
    }
    for (let warmup = 0; warmup < 6; warmup++) {
      await time("before");
      await time("after");
    }
    await time("control");
    const comparisons = [["AA", "before", 12], ["AB", "after", 24]] as const;
    const trials = cohort === "ordinary" ? [...comparisons, ["CB", "after", 24] as const] : comparisons;
    for (const [comparison, right, pairs] of trials) {
      const left = comparison === "CB" ? "control" : "before";
      for (let pair = 0; pair < pairs; pair++) {
        const order = pair % 2 === 0 ? [left, right] : [right, left];
        const first = await time(order[0]);
        const second = await time(order[1]);
        samples.push([scope, comparison, pair + 1, order.join("/"), first.toFixed(6), second.toFixed(6)].join("\t"));
      }
    }
    const genericPlans: Record<string, unknown> = {};
    if (client) {
      await execute("SET plan_cache_mode = force_generic_plan");
      for (const name of ["before", "after"]) {
        await execute(`PREPARE trial_${name}(text, text, bigint, text, bigint, int, text, text) AS ${bound[name]}`);
        const rows = await client.unsafe(`EXPLAIN (ANALYZE, BUFFERS, TIMING OFF, FORMAT JSON) EXECUTE trial_${name}(${values.join(",")})`);
        genericPlans[name] = rows[0]["QUERY PLAN"][0];
      }
      await execute("DEALLOCATE ALL; RESET plan_cache_mode");
    }
    evidence[scope] = { ids, genericPlans, plans: client ? plans : Object.fromEntries(Object.entries(statements).map(([name, sql]) =>
      [name, local!.query(`EXPLAIN QUERY PLAN ${sql}`).all()])) };
  }
  const version = client ? (await client`SELECT version()`)[0].version : local!.query("SELECT sqlite_version() AS version").get();
  await Bun.write(`${output}.json`, JSON.stringify({ backend, version, history, cohort, evidence }, null, 2) + "\n");
  await Bun.write(`${output}.tsv`, samples.join("\n") + "\n");
} finally {
  if (client) {
    try {
      await execute(`DROP SCHEMA IF EXISTS ${schema} CASCADE`);
    } finally {
      await client.close();
    }
  }
  local?.close();
}
