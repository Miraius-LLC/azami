import { CString, FFIType, dlopen, ptr, type Pointer } from "bun:ffi";
import { Database } from "bun:sqlite";
import { readFileSync } from "node:fs";
import { join } from "node:path";

const directory = process.env.AZAMI_SCAN_TMP;
const library = process.env.AZAMI_SQLITE_SCANSTATUS_LIB;
if (!directory || !library || process.env.AZAMI_TEST_POSTGRES_DISPOSABLE !== "1"
    || !process.env.PGHOST?.startsWith("/") || process.env.PGDATABASE !== "cancellation_index") {
  throw new Error("Use a private SQLite directory and the disposable cancellation_index database");
}

const root = "packages/storage";
const source = readFileSync(join(root, "src/ledger/cancellation.rs"), "utf8");
const query = source.match(/const SQL: &str = "(SELECT sequence, run_id, event_id FROM azami_ledger_events[^"]+)";/)?.[1];
if (!query) throw new Error("Could not find the cancellation discovery query");

const expectedIndex = "azami_ledger_events_cancellation_notice";
const events = 65_000;
const rows = `WITH RECURSIVE numbers(n) AS (
  SELECT 1 UNION ALL SELECT n + 1 FROM numbers WHERE n < ${events}
)
INSERT INTO azami_ledger_events
  (event_id, run_id, event_type, schema_version, occurred_at, node_id, transition)
SELECT 'event:' || n, 'team:' || (n % 8),
  CASE WHEN n IN (5000, 35000, 53000) OR n > ${events - 40} OR n % 1500 = 0
    THEN 'cancellation_notice_registered' ELSE 'delivery_registered' END,
  1, n,
  CASE WHEN n IN (5000, 35000, 53000) THEN 'few'
    WHEN n > ${events - 40} THEN 'tail'
    WHEN n % 1500 = 0 THEN 'other'
    WHEN n % 3 = 0 THEN 'empty'
    WHEN n % 3 = 1 THEN 'few' ELSE 'tail' END,
  '{}'
FROM numbers;`;

const cases = [
  { label: "zero", node: "empty", after: 0, expected: [] },
  { label: "sparse", node: "few", after: 0, expected: [5000, 35000, 53000] },
  { label: "tail-first", node: "tail", after: 0, expected: Array.from({ length: 32 }, (_, i) => 64_961 + i) },
  { label: "tail-next", node: "tail", after: 64_992, expected: Array.from({ length: 8 }, (_, i) => 64_993 + i) },
  { label: "tail-end", node: "tail", after: 65_000, expected: [] },
  { label: "tail-rewind", node: "tail", after: 0, expected: Array.from({ length: 32 }, (_, i) => 64_961 + i) },
];

function migration(backend: "sqlite" | "postgres") {
  const number = backend === "sqlite" ? "0022" : "0018";
  const statements = readFileSync(join(root, "migrations", backend, `${number}_index_deferred_recovery.sql`), "utf8")
    .split(";").map(sql => sql.trim()).filter(Boolean);
  if (statements.length !== 2 || !statements[1].includes(expectedIndex)) {
    throw new Error("Expected deferred and cancellation indexes in one migration");
  }
  return { deferred: `${statements[0]};`, cancellation: `${statements[1]};` };
}

const sqlite = dlopen(library, {
  sqlite3_open: { args: [FFIType.cstring, FFIType.ptr], returns: FFIType.i32 },
  sqlite3_close: { args: [FFIType.ptr], returns: FFIType.i32 },
  sqlite3_prepare_v2: { args: [FFIType.ptr, FFIType.cstring, FFIType.i32, FFIType.ptr, FFIType.ptr], returns: FFIType.i32 },
  sqlite3_bind_text: { args: [FFIType.ptr, FFIType.i32, FFIType.cstring, FFIType.i32, FFIType.i64], returns: FFIType.i32 },
  sqlite3_bind_int64: { args: [FFIType.ptr, FFIType.i32, FFIType.i64], returns: FFIType.i32 },
  sqlite3_step: { args: [FFIType.ptr], returns: FFIType.i32 },
  sqlite3_column_int: { args: [FFIType.ptr, FFIType.i32], returns: FFIType.i32 },
  sqlite3_column_text: { args: [FFIType.ptr, FFIType.i32], returns: FFIType.ptr },
  sqlite3_stmt_scanstatus: { args: [FFIType.ptr, FFIType.i32, FFIType.i32, FFIType.ptr], returns: FFIType.i32 },
  sqlite3_finalize: { args: [FFIType.ptr], returns: FFIType.i32 },
  sqlite3_libversion: { args: [], returns: FFIType.ptr },
}).symbols;

function cstring(value: string) {
  return Buffer.from(`${value}\0`);
}

function ok(result: number) {
  if (result !== 0) throw new Error(`SQLite returned ${result}`);
}

function validate(label: string, sequences: number[], expected: number[]) {
  if (JSON.stringify(sequences) !== JSON.stringify(expected)) {
    throw new Error(`${label}: expected ${expected}, got ${sequences}`);
  }
}

function sqliteProbe(db: Pointer, sql: string, fixture: typeof cases[number], explain: boolean) {
  const output = new BigUint64Array(1);
  ok(sqlite.sqlite3_prepare_v2(db, cstring(sql), -1, ptr(output), null));
  const statement = Number(output[0]) as Pointer;
  try {
    // SQLITE_TRANSIENT makes SQLite copy the parameter before the call returns.
    ok(sqlite.sqlite3_bind_text(statement, 1, cstring(fixture.node), -1, -1n));
    ok(sqlite.sqlite3_bind_int64(statement, 2, BigInt(fixture.after)));
    const sequences: number[] = [];
    const details: string[] = [];
    let status = sqlite.sqlite3_step(statement);
    while (status === 100) {
      if (explain) details.push(new CString(sqlite.sqlite3_column_text(statement, 3)).toString());
      else sequences.push(sqlite.sqlite3_column_int(statement, 0));
      status = sqlite.sqlite3_step(statement);
    }
    if (status !== 101) throw new Error(`SQLite step returned ${status}`);
    if (explain) return { sequences, details, visited: 0 };
    const visited = new BigInt64Array(1);
    // SQLITE_SCANSTAT_NVISIT is operation 1; loop 0 is the ledger scan.
    const result = sqlite.sqlite3_stmt_scanstatus(statement, 0, 1, ptr(visited));
    // An impossible rowid bound can produce a plan with zero loop iterations.
    if (result !== 0) throw new Error("SQLite statement scan status is unavailable");
    return { sequences, details, visited: Number(visited[0]) };
  } finally {
    ok(sqlite.sqlite3_finalize(statement));
  }
}

function psql(sql: string) {
  const command = Bun.spawnSync(["psql", "-X", "-q", "-t", "-A", "-v", "ON_ERROR_STOP=1"], {
    stdin: Buffer.from(sql), stderr: "pipe", stdout: "pipe",
  });
  if (command.exitCode !== 0) throw new Error(command.stderr.toString());
  return command.stdout.toString().trim();
}

type Plan = {
  "Node Type": string;
  "Relation Name"?: string;
  "Index Name"?: string;
  "Actual Rows": number;
  "Actual Loops": number;
  "Rows Removed by Filter"?: number;
  "Rows Removed by Index Recheck"?: number;
  "Shared Hit Blocks"?: number;
  "Shared Read Blocks"?: number;
  Plans?: Plan[];
};

function ledgerScan(plan: Plan): Plan {
  if (plan["Relation Name"] === "azami_ledger_events") return plan;
  if (plan.Plans?.length === 1) return ledgerScan(plan.Plans[0]);
  throw new Error(`Unexpected plan node ${plan["Node Type"]}`);
}

function scanIndex(plan: Plan): string | undefined {
  return plan["Index Name"] ?? (plan.Plans?.length === 1 ? scanIndex(plan.Plans[0]) : undefined);
}

console.log(`fixture events=${events} sqlite=${new CString(sqlite.sqlite3_libversion())} postgres=${psql("SHOW server_version")}`);
const file = join(directory, "cancellation.sqlite");
const sqliteSchema = readFileSync(join(root, "migrations/sqlite/0020_v003_baseline.sql"), "utf8");
const sqliteIndexes = migration("sqlite");
const pgSchema = readFileSync(join(root, "migrations/postgres/0016_v003_baseline.sql"), "utf8");
const pgIndexes = migration("postgres");
const seed = new Database(file);
try {
  seed.exec(`${sqliteSchema}\n${sqliteIndexes.deferred}\n${rows}\nANALYZE;`);
  psql(`${pgSchema}\n${pgIndexes.deferred}\n${rows}\nANALYZE;`);
  for (const phase of ["before", "after"]) {
    if (phase === "after") {
      seed.exec(`${sqliteIndexes.cancellation}\nANALYZE;`);
      psql(`${pgIndexes.cancellation}\nANALYZE;`);
    }
    const db = new BigUint64Array(1);
    ok(sqlite.sqlite3_open(cstring(file), ptr(db)));
    const connection = Number(db[0]) as Pointer;
    try {
      for (const fixture of cases) {
        const plan = sqliteProbe(connection, `EXPLAIN QUERY PLAN ${query}`, fixture, true).details.join(" | ");
        const { sequences, visited } = sqliteProbe(connection, query, fixture, false);
        validate(fixture.label, sequences, fixture.expected);
        if (phase === "after" && (!plan.includes(expectedIndex) || visited !== sequences.length)) {
          throw new Error(`SQLite index/row count mismatch: ${plan}, visited=${visited}`);
        }
        console.log(`sample backend=sqlite phase=${phase} case=${fixture.label} after=${fixture.after} returned=${sequences.length} visited=${visited} plan=${plan}`);
      }
    } finally {
      ok(sqlite.sqlite3_close(connection));
    }
    for (const mode of ["force_generic_plan", "force_custom_plan"]) {
      for (const fixture of cases) {
        const argumentsSql = `('${fixture.node}', ${fixture.after})`;
        const data = psql(`SET plan_cache_mode TO ${mode};
          PREPARE probe(text, bigint) AS ${query};
          EXPLAIN (ANALYZE, BUFFERS, TIMING OFF, FORMAT JSON) EXECUTE probe${argumentsSql};
          \\echo sequence
          EXECUTE probe${argumentsSql};`);
        const [planJson, sequenceRows] = data.split(/\nsequence(?:\n|$)/);
        const plan = ledgerScan(JSON.parse(planJson)[0].Plan);
        const sequences = sequenceRows ? sequenceRows.split("\n").map(row => Number(row.split("|")[0])) : [];
        validate(fixture.label, sequences, fixture.expected);
        const removed = (plan["Rows Removed by Filter"] ?? 0) + (plan["Rows Removed by Index Recheck"] ?? 0);
        const visited = (plan["Actual Rows"] + removed) * plan["Actual Loops"];
        const index = scanIndex(plan);
        const matching = fixture.node === "tail" ? events - Math.max(events - 40, fixture.after) : fixture.expected.length;
        if (phase === "after" && fixture.after === 0
            && (index !== expectedIndex || removed !== 0 || visited < sequences.length || visited > matching)) {
          throw new Error(`PostgreSQL index/row count mismatch: ${JSON.stringify(plan)}`);
        }
        console.log(`sample backend=postgres mode=${mode} phase=${phase} case=${fixture.label} after=${fixture.after} returned=${sequences.length} visited=${visited} removed=${removed} hit=${plan["Shared Hit Blocks"] ?? 0} read=${plan["Shared Read Blocks"] ?? 0} plan=${plan["Node Type"]} ${index ?? ""}`.trimEnd());
        console.log(`plan phase=${phase} mode=${mode} case=${fixture.label} ${JSON.stringify(JSON.parse(planJson)[0].Plan)}`);
      }
    }
  }
} finally {
  seed.close();
}
