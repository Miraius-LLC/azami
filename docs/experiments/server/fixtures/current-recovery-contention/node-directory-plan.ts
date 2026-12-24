import { SQL } from "bun";
import { readFileSync } from "node:fs";

function literal(source: string, expression: RegExp) {
  const found = source.match(expression);
  if (!found) throw new Error("SQL did not match");
  return found[1];
}
function statements(directory: string) {
  const source = readFileSync(directory + "/workers.rs", "utf8");
  const macro = source.split("macro_rules! coordinator_teams_sql")[1].split("macro_rules! inventory_sql")[0];
  const expand = (params: Record<string, string>) => {
    const concat = literal(macro, /concat!\(([\s\S]*?)\n        \)/);
    return [...concat.matchAll(/"([^"]*)"|\$(prefix|nodes|payload|start|select)\b/g)]
      .map((match) => match[1] ?? params[match[2]]).join("");
  };
  const inventory = source.split("macro_rules! inventory_sql")[1].split("macro_rules! revoked_node_teams_sql")[0];
  const [prefix, nodes, select] = [...inventory.matchAll(/"([^"]+)"/g)].map((match) => match[1]);
  const payload = "CAST(e.transition AS jsonb)";
  const start = "CAST(started.transition AS jsonb)";
  const ledger = readFileSync(directory + "/ledger.rs", "utf8");
  const discovery = literal(ledger, /macro_rules! select_discovery_histories[\s\S]*?"([^"]+)"/);
  const enrolled = literal(ledger, /const READ_ENROLLED_DIRECTORY_HISTORIES[\s\S]*?"([^"]+)"/);
  return {
    inventory: expand({ prefix, nodes, payload, start, select }),
    revoked: expand({ prefix: "", nodes: "$1", payload, start,
      select: "SELECT team_name, run_id, member_id FROM coordinator_teams ORDER BY team_name, run_id" }),
    directory: discovery + enrolled + " ORDER BY run_id, sequence",
  };
}

const quote = (value: unknown) => "'" + String(value).replaceAll("'", "''") + "'";
const endpoint = Bun.env.AZAMI_REOFFER_RESTORED;
if (!endpoint || new URL(endpoint).hostname !== "127.0.0.1" ||
    new URL(endpoint).pathname !== "/measure_restored") throw new Error("Disposable restoration required");
const sql = new SQL(endpoint, { max: 1, prepare: false });
const explain = async (statement: string) => {
  const [row] = await sql.unsafe("EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON) " + statement);
  const raw = row["QUERY PLAN"];
  return (typeof raw === "string" ? JSON.parse(raw) : raw)[0];
};
const describe = (node: Record<string, any>, depth = 0) => {
  console.log([depth, node["Node Type"], node["Join Type"] ?? "-", node["Subplan Name"] ?? "-",
    node["Actual Loops"], node["Actual Rows"], node["Actual Total Time"], node["Rows Removed by Filter"] ?? 0,
    node["Shared Hit Blocks"] ?? 0, node["Shared Read Blocks"] ?? 0].join("\t"));
  for (const child of node.Plans ?? []) describe(child, depth + 1);
};
let stage = "setup";
try {
  if (Bun.argv[2] === "diagnose") {
    await sql.unsafe("BEGIN READ WRITE");
    await sql.unsafe("ANALYZE");
    await sql.unsafe("COMMIT");
  }
  const [{ nodes, seats, events }] = await sql.unsafe(`SELECT
    (SELECT COUNT(*) FROM azami_worker_registrations) AS nodes,
    (SELECT COUNT(*) FROM azami_delivery_seats) AS seats,
    (SELECT COUNT(*) FROM azami_ledger_events) AS events`);
  const [target] = await sql.unsafe(`SELECT w.origin, w.node_id,
    (SELECT MAX(occurred_at) FROM azami_ledger_events) AS now
    FROM azami_worker_registrations w
    JOIN azami_delivery_seats s USING (node_id)
    WHERE (w.worker_digest IS NOT NULL AND NOT w.revoked) OR (w.worker_digest IS NULL AND w.revoked)
    GROUP BY w.origin, w.node_id
    ORDER BY COUNT(*) DESC, w.node_id LIMIT 1`);
  console.log(["fixture", nodes, seats, events].join("\t"));
  const mode = Bun.argv[2];
  const old = statements(Bun.argv[3]);
  const next = mode === "compare" ? statements(Bun.argv[4]) : old;
  const args = { inventory: [quote(target.origin), "''", Number(target.now), 25], revoked: [quote(target.node_id)], directory: [quote(target.node_id)] };
  const types = { inventory: "text,text,bigint,bigint", revoked: "text", directory: "text" };
  await sql.unsafe("SET statement_timeout = '3500ms'");
  for (const key of ["inventory", "revoked", "directory"] as const) {
    stage = key;
    const prepare = (name: string, statement: string) =>
      sql.unsafe(`PREPARE ${name} (${types[key]}) AS ${statement}`);
    const execute = (name: string) => `EXECUTE ${name}(${args[key].join(",")})`;
    await prepare("before", old[key]);
    if (mode === "diagnose") {
      const p = await explain(execute("before"));
      console.log([key, p["Planning Time"], p["Execution Time"]].join("\t"));
      describe(p.Plan);
    } else {
      await prepare("after", next[key]);
      const first = await sql.unsafe(execute("before"));
      const second = await sql.unsafe(execute("after"));
      if (JSON.stringify(first) !== JSON.stringify(second)) throw new Error("Ordered rows changed");
      console.log(["equal", key, first.length].join("\t"));
      for (let i = 1; i <= 20; i++) {
        for (const arm of i % 2 ? ["before", "after"] : ["after", "before"]) {
          const p = await explain(execute(arm));
          console.log([key, i, arm, p["Planning Time"], p["Execution Time"], p.Plan["Actual Rows"]].join("\t"));
        }
      }
    }
    await sql.unsafe("DEALLOCATE ALL");
  }
} catch (error) {
  console.error(stage + ": " + (error?.errno ?? error?.code ?? "fixture_error"));
  process.exitCode = 1;
} finally {
  await sql.close();
}
