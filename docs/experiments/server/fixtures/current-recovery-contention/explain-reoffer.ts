import { SQL } from "bun";
import { readFileSync } from "node:fs";

const root = process.cwd();
const path = "packages/storage/src/ledger.rs";
const base = readFileSync(path, "utf8");
const start = base.indexOf("pub async fn pending_delivery_reoffers(");
if (start < 0) throw new Error("reoffer source missing");
const source = base.slice(start);
const readSql = (name: string) => {
  const sql = source.match(new RegExp(`const ${name}: &str = "([^"]+)";`))?.[1];
  if (!sql) throw new Error("production statement missing");
  return sql;
};
const runs = readSql("RUNS");
const watermark = readSql("WATERMARK");
const grouped = readFileSync(
  `${root}/docs/experiments/server/fixtures/current-recovery-contention/reoffer-grouped.sql`,
  "utf8",
).trim();
const membership = runs.replace(
  /NOT EXISTS \(\s*SELECT 1 FROM azami_ledger_events AS ended\s*WHERE ended.run_id = changed.run_id AND ended.event_type = \$5\s*\)/,
  "changed.run_id NOT IN (SELECT run_id FROM azami_ledger_events WHERE event_type = $5)",
);
if (membership === runs) throw new Error("anti-membership fixture does not match source");

const url = Bun.env.AZAMI_REOFFER_RESTORED;
if (
  !url ||
  new URL(url).hostname !== "127.0.0.1" ||
  Bun.env.AZAMI_TEST_POSTGRES_DISPOSABLE !== "1"
) throw new Error("use a disposable loopback database");
const open = () => new SQL(url, { max: 1, prepare: false });
const settings = ["auto", "force_custom_plan", "force_generic_plan"] as const;
const stat = "SELECT COUNT(*)::int AS columns FROM pg_stats WHERE schemaname='public' AND tablename='azami_ledger_events'";

type Plan = {
  "Node Type": string;
  "Join Type"?: string;
  "Actual Loops": number;
  "Actual Rows": number;
  "Rows Removed by Filter"?: number;
  "Rows Removed by Join Filter"?: number;
  "Shared Hit Blocks"?: number;
  "Shared Read Blocks"?: number;
  Plans?: Plan[];
};

function scrub(plan: Plan): unknown {
  return {
    node: plan["Node Type"],
    join: plan["Join Type"],
    loops: plan["Actual Loops"],
    rows_per_loop: plan["Actual Rows"],
    removed_per_loop: plan["Rows Removed by Filter"],
    rejected_join_per_loop: plan["Rows Removed by Join Filter"],
    shared_hit: plan["Shared Hit Blocks"],
    shared_read: plan["Shared Read Blocks"],
    children: plan.Plans?.map(scrub),
  };
}

const shape = async () => {
  const db = open();
  try {
    const rows = await db.unsafe(`
      WITH per_team AS (
        SELECT run_id, COUNT(*) AS rows, BOOL_OR(event_type='run_ended') AS ended
        FROM azami_ledger_events GROUP BY run_id
      ), eligible AS (
        SELECT DISTINCT e.node_id, e.run_id, t.rows
        FROM azami_ledger_events e JOIN per_team t USING (run_id)
        WHERE e.node_id IS NOT NULL AND NOT t.ended AND e.event_type IN
          ('delivery_registered', 'delivery_fenced_offer_reserved',
           'delivery_successor_registered', 'delivery_rebound_registered')
      )
      SELECT quote_literal(e.node_id) AS node,
        (SELECT COALESCE(MAX(sequence),0) FROM azami_ledger_events)::bigint AS through
      FROM eligible e GROUP BY e.node_id ORDER BY SUM(e.rows) DESC, e.node_id LIMIT 1
    `);
    if (rows.length !== 1) throw new Error("no eligible Node");
    return { node: rows[0].node as string, through: BigInt(rows[0].through) };
  } finally {
    await db.close();
  }
};

const main = async () => {
  const input = await shape();
  const args = (cursor: bigint) =>
    `(${input.node}, 'delivery_registered', 'delivery_fenced_offer_reserved', ${cursor}, 'run_ended')`;
  const phase = Bun.env.AZAMI_PLAN_PHASE;
  if (phase !== "restored" && phase !== "analyzed" && phase !== "compare") throw new Error("fixture phase");
  const master = open();
  try {
    const [statistics] = await master.unsafe(stat);
    console.log(JSON.stringify({ kind: "statistics", phase, columns: statistics.columns }));
    if (phase === "restored" ? statistics.columns !== 0 : statistics.columns === 0) {
      throw new Error("statistics do not match the phase");
    }
    if (phase === "compare") {
      for (const cursor of [0n, input.through / 2n, input.through]) {
        const result: string[] = [];
        for (const statement of [runs, grouped, membership]) {
          await master.unsafe(`PREPARE equivalence (text,text,text,bigint,text) AS ${statement}`);
          const rows = await master.unsafe(`EXECUTE equivalence${args(cursor)}`);
          result.push(JSON.stringify(rows));
          await master.unsafe("DEALLOCATE equivalence");
        }
        if (result.some((rows) => rows !== result[0])) throw new Error("result mismatch");
      }
    }
  } finally {
    await master.close();
  }
  for (const mode of settings) {
    const db = open();
    try {
      await db.unsafe(`SET plan_cache_mode=${mode}`);
      if (phase !== "compare") await db.unsafe(`PREPARE watermark_probe AS ${watermark}`);
      const variants = phase === "compare"
        ? [["original", runs], ["grouped", grouped], ["membership", membership]]
        : [["original", runs]];
      for (const [variant, sql] of variants) {
        await db.unsafe(`PREPARE ${variant}_probe (text,text,text,bigint,text) AS ${sql}`);
      }
      for (let sample = 1; sample <= (phase === "compare" ? 20 : 15); sample++) {
        const names = variants.map(([variant]) => [variant, args(0n)] as const);
        if (phase !== "compare") names.unshift(["watermark", ""]);
        // Rotate order, preserving each prepared statement's execution count.
        for (let i = 0; i < names.length; i++) {
          const [variant, parameters] = names[(i + sample) % names.length];
          const name = variant + "_probe";
          const rows = await db.unsafe(
            `EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON) EXECUTE ${name}${parameters}`,
          );
          const plan = rows[0]["QUERY PLAN"][0];
          const [counter] = await db.unsafe(
            "SELECT generic_plans::int, custom_plans::int FROM pg_prepared_statements WHERE name = $1",
            [name],
          );
          console.log(JSON.stringify({
            kind: "sample", phase, mode, variant, sample,
            ...counter,
            execution_ms: plan["Execution Time"],
            planning_ms: plan["Planning Time"],
            plan: scrub(plan.Plan),
          }));
        }
      }
    } finally {
      await db.close();
    }
  }
};

main().catch(() => {
  console.error("Reoffer plan probe failed. Check the private fixture setup.");
  process.exitCode = 1;
});
