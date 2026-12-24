import { Database } from "bun:sqlite";
import { SQL } from "bun";
import { readFileSync } from "node:fs";

const root = process.cwd();
const query = readFileSync(`${root}/packages/storage/src/ledger/cancellation.rs`, "utf8")
  .match(/const SQL: &str = "(SELECT sequence, run_id, event_id .*? LIMIT 32)";/)?.[1];
if (!query) throw new Error("Cancellation discovery query changed");
const table = "azami_ledger_events";
const indexName = "azami_ledger_events_cancellation_notice";
const notice = "cancellation_notice_registered";
const unrelated = "delivery_deferred";
const index = `CREATE INDEX ${indexName} ON ${table}(node_id, sequence)
  WHERE event_type = '${notice}'`;
const columns = "(event_id, run_id, node_id, event_type, schema_version, occurred_at, transition)";
const values = (offset: number, type: string) =>
  `'fixture-' || (n + ${offset}), 'fixture-team', 'fixture-node', ${type}, 1, 1, '{}'`;
const expected = Array.from({ length: 32 }, (_, i) => 64961 + i).join(",");
const rowIds = (rows: { sequence: number | string }[]) =>
  rows.map((row) => Number(row.sequence)).join(",");
const seedType = `CASE WHEN n > 64960 THEN '${notice}' ELSE '${unrelated}' END`;
const pgUrls = [Bun.env.AZAMI_PROBE_PG_A, Bun.env.AZAMI_PROBE_PG_B];
if (pgUrls.some(Boolean) && (
  Bun.env.AZAMI_TEST_POSTGRES_DISPOSABLE !== "1" ||
  pgUrls.some((url) => !url || new URL(url).hostname !== "127.0.0.1") ||
  pgUrls[0] === pgUrls[1]
)) throw new Error("Use distinct disposable loopback PostgreSQL databases");

type Backend = {
  verify(): Promise<void>;
  read(): Promise<unknown>;
  write(type: string): Promise<number | undefined>;
  close(): Promise<void>;
};

async function sqlite(arm: string): Promise<Backend> {
  const db = new Database(":memory:");
  db.exec(readFileSync(`${root}/packages/storage/migrations/sqlite/0001_v003_baseline.sql`, "utf8"));
  const seed = `INSERT INTO ${table} ${columns}
    WITH RECURSIVE numbers(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM numbers WHERE n<65000)
    SELECT ${values(0, seedType)} FROM numbers`;
  db.exec(seed);
  const before = (db.query("PRAGMA page_count").get() as { page_count: number }).page_count;
  if (arm === "B") db.exec(index);
  const after = (db.query("PRAGMA page_count").get() as { page_count: number }).page_count;
  const pageSize = (db.query("PRAGMA page_size").get() as { page_size: number }).page_size;
  db.exec("ANALYZE");
  const statement = db.query<{ sequence: number }, [string, number]>(query!);
  const write = (type: string) => db.exec(`INSERT INTO ${table} ${columns}
    WITH RECURSIVE numbers(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM numbers WHERE n<1000)
    SELECT ${values(65000, `'${type}'`)} FROM numbers`);
  return {
    async verify() {
      const plan = db.query("EXPLAIN QUERY PLAN " + query).all("fixture-node", 0);
      if (rowIds(statement.all("fixture-node", 0)) !== expected) throw new Error("SQLite changed result");
      if (JSON.stringify(plan).includes(indexName) !== (arm === "B")) throw new Error("SQLite unexpected plan");
      console.log(JSON.stringify({ kind: "plan", backend: "sqlite", arm, plan, index_bytes: (after - before) * pageSize }));
    },
    async read() { return statement.all("fixture-node", 0); },
    async write(type) {
      db.exec("BEGIN");
      try { write(type); } finally { db.exec("ROLLBACK"); }
      return undefined;
    },
    async close() { db.close(); },
  };
}

async function postgres(arm: string, url: string): Promise<Backend> {
  const db = new SQL(url, { max: 1 });
  const rows = (count: number, offset: number, type: string) =>
    `INSERT INTO ${table} ${columns} SELECT ${values(offset, type)} FROM generate_series(1,${count}) AS numbers(n)`;
  await db.unsafe(rows(65000, 0, seedType));
  if (arm === "B") await db.unsafe(index);
  await db.unsafe(`ANALYZE ${table}`);
  return {
    async verify() {
      const plan = await db.unsafe("EXPLAIN (FORMAT JSON) " + query, ["fixture-node", 0]);
      if (rowIds(await db.unsafe(query!, ["fixture-node", 0])) !== expected) throw new Error("PostgreSQL changed result");
      if (JSON.stringify(plan).includes(indexName) !== (arm === "B")) throw new Error("PostgreSQL unexpected plan");
      const size = arm === "B" ? Number((await db.unsafe(`SELECT pg_relation_size('${indexName}') AS bytes`))[0].bytes) : 0;
      console.log(JSON.stringify({ kind: "plan", backend: "postgres", arm, plan, index_bytes: size }));
    },
    async read() { return db.unsafe(query!, ["fixture-node", 0]); },
    async write(type) {
      const [before] = await db.unsafe("SELECT pg_current_wal_insert_lsn() AS lsn");
      await db.unsafe("BEGIN");
      try { await db.unsafe(rows(1000, 65000, `'${type}'`)); } finally { await db.unsafe("ROLLBACK"); }
      const [wal] = await db.unsafe("SELECT pg_wal_lsn_diff(pg_current_wal_insert_lsn(), $1::pg_lsn) AS bytes", [before.lsn]);
      return Number(wal.bytes);
    },
    async close() { await db.close(); },
  };
}

const pairs = [
  ...Array.from({ length: 2 }, () => ["warm", "AB"] as const),
  ...Array.from({ length: 8 }, () => ["AA", "AA"] as const),
  ...Array.from({ length: 16 }, (_, i) => ["AB", i % 2 ? "BA" : "AB"] as const),
];

for (const backend of pgUrls[0] ? ["postgres"] : ["sqlite"]) {
  const arms = {
    A: backend === "sqlite" ? await sqlite("A") : await postgres("A", pgUrls[0]!),
    B: backend === "sqlite" ? await sqlite("B") : await postgres("B", pgUrls[1]!),
  };
  try {
    for (const arm of Object.values(arms)) await arm.verify();
    for (const metric of ["read", "ordinary_write", "notice_write"]) {
      for (const [pair, [phase, order]] of pairs.entries()) {
        for (const [position, letter] of [...order].entries()) {
          const arm = letter as keyof typeof arms;
          const started = performance.now();
          let walBytes;
          if (metric === "read") {
            for (let i = 0; i < 16; i++) await arms[arm].read();
          } else {
            walBytes = await arms[arm].write(metric === "notice_write" ? notice : unrelated);
          }
          const elapsed = (performance.now() - started) / (metric === "read" ? 16 : 1);
          console.log(JSON.stringify({ kind: "sample", backend, metric, phase, pair, position, arm, ms: elapsed, wal_bytes: walBytes }));
        }
      }
    }
  } finally {
    await arms.A.close();
    await arms.B.close();
  }
}
