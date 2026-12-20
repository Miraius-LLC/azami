import { Database } from "bun:sqlite";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { join } from "node:path";

const sqliteSchema = readFileSync("packages/storage/migrations/sqlite/0020_v003_baseline.sql", "utf8");
const postgresSchema = readFileSync("packages/storage/migrations/postgres/0016_v003_baseline.sql", "utf8");
function deferredIndex(file: string): string {
  // This trial preceded the cancellation index in the same migration.
  const statement = readFileSync(file, "utf8").split(";")[0];
  if (!statement.includes("CREATE INDEX azami_ledger_events_deferred_recovery")) {
    throw new Error("Expected the deferred recovery index statement");
  }
  return `${statement};`;
}
const sqliteIndex = deferredIndex("packages/storage/migrations/sqlite/0022_index_deferred_recovery.sql");
const postgresIndex = deferredIndex("packages/storage/migrations/postgres/0018_index_deferred_recovery.sql");
const directory = process.env.AZAMI_SCAN_TMP;
if (!directory || process.env.AZAMI_TEST_POSTGRES_DISPOSABLE !== "1"
    || !process.env.PGHOST?.startsWith("/") || process.env.PGDATABASE !== "recovery_lock") {
  throw new Error("Use the dedicated temporary SQLite directory and disposable PostgreSQL socket");
}

const columns = "event_id, run_id, event_type, schema_version, occurred_at, node_id, transition";
const candidateQuery = `SELECT sequence FROM azami_ledger_events
  WHERE node_id = 'node:0' AND sequence < 9000000
  AND event_type IN ('delivery_deferred', 'delivery_capacity_deferred',
                     'delivery_input_not_sent', 'delivery_rebound_registered')
  ORDER BY sequence DESC LIMIT 32`;
const eventType = `CASE WHEN n % 32 = 0 THEN
  CASE (n / 32) % 4 WHEN 0 THEN 'delivery_deferred' WHEN 1 THEN 'delivery_capacity_deferred'
    WHEN 2 THEN 'delivery_input_not_sent' ELSE 'delivery_rebound_registered' END
  ELSE 'delivery_registered' END`;

function psql(sql: string): string {
  const command = Bun.spawnSync(["psql", "-X", "-q", "-t", "-A", "-v", "ON_ERROR_STOP=1"], {
    stdin: Buffer.from(sql),
    stderr: "pipe",
    stdout: "pipe",
  });
  if (command.exitCode !== 0) throw new Error(command.stderr.toString());
  return command.stdout.toString().trim();
}

for (const count of [65_000, 260_000]) {
  for (const sample of [1, 2, 3]) {
    const scratch = mkdtempSync(join(directory, "index-"));
    try {
      const sqlite = new Database(join(scratch, "ledger.sqlite"));
      try {
        sqlite.exec(sqliteSchema);
        sqlite.exec(`WITH RECURSIVE numbers(n) AS
          (SELECT 1 UNION ALL SELECT n + 1 FROM numbers WHERE n < ${count})
          INSERT INTO azami_ledger_events (${columns})
          SELECT 'event:' || n, 'team:' || n % 8, ${eventType}, 1, n, 'node:' || n % 4,
            replace(hex(zeroblob(128)), '0', 'x') FROM numbers;`);
        sqlite.exec("BEGIN IMMEDIATE");
        const started = performance.now();
        sqlite.exec(sqliteIndex);
        sqlite.exec("COMMIT");
        console.log(`lock backend=sqlite events=${count} sample=${sample} ms=${(performance.now() - started).toFixed(3)}`);
        if (sample === 1) {
          sqlite.exec("ANALYZE");
          const plan = JSON.stringify(sqlite.query(`EXPLAIN QUERY PLAN ${candidateQuery}`).all());
          console.log(`plan backend=sqlite events=${count} ${plan}`);
          if (!plan.includes("azami_ledger_events_deferred_recovery")) throw new Error(plan);
        }
      } finally {
        sqlite.close();
      }

      const schema = `fixture_${count}_${sample}`;
      psql(`CREATE SCHEMA ${schema}; SET search_path TO ${schema};
        ${postgresSchema}
        INSERT INTO azami_ledger_events (${columns})
        SELECT 'event:' || n, 'team:' || n % 8, ${eventType}, 1, n, 'node:' || n % 4,
          repeat('x', 256) FROM generate_series(1, ${count}) n;`);
      const milliseconds = psql(`SET search_path TO ${schema};
        BEGIN;
        LOCK TABLE azami_ledger_events IN SHARE MODE;
        SELECT clock_timestamp() AS lock_start \\gset
        ${postgresIndex}
        COMMIT;
        SELECT round((EXTRACT(epoch FROM clock_timestamp() - :'lock_start'::timestamptz) * 1000)::numeric, 3);`);
      console.log(`lock backend=postgres events=${count} sample=${sample} ms=${milliseconds}`);
      if (sample === 1) {
        const plan = psql(`SET search_path TO ${schema}; ANALYZE;
          EXPLAIN (COSTS OFF) ${candidateQuery};`);
        console.log(`plan backend=postgres events=${count} ${plan.replaceAll("\n", " ")}`);
        if (!plan.includes("azami_ledger_events_deferred_recovery")) throw new Error(plan);
      }
      psql(`DROP SCHEMA ${schema} CASCADE;`);
    } finally {
      rmSync(scratch, { recursive: true });
    }
  }
}
