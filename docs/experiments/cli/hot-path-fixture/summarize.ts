// Calculate per-invocation durations without adding nested intervals.
import { readFileSync } from "node:fs";
const read = (path: string) => readFileSync(path, "utf8").split("\n");
const rank = (xs: number[], p: number) =>
  [...xs].sort((a, b) => a - b)[Math.ceil(xs.length * p) - 1]!;
const ms = (ns: number) => (ns / 1e6).toFixed(2);
const show = (xs: number[]) => xs.length ? ms(rank(xs, 0.5)) : "—";
const names = ["task-list", "task-read", "task-wait", "message-read", "message-write", "team-show"];
type Trace = {
  caseId: string; name: string; start: bigint; total: number; main?: bigint; runtime?: bigint;
  observe: number[]; http: number[]; render?: number;
  server: number[]; entry: number[]; sql: number[]; sqlKinds: string[]; rows: number;
};
let caseId = "";
let trace: Trace | undefined;
let server: number[] = [], entry: number[] = [], sql: number[] = [], kinds: string[] = [];
let rows = 0;
const traces: Trace[] = [];
const seen = new Set<string>();
const native: number[] = [], readDone: number[] = [];
for (const line of read(process.argv[2]!)) {
  const [tag, a = "", b = "", c = "", d = "", e = ""] = line.split(" ");
  if (tag === "HOT_CASE") {
    caseId = b;
    trace = undefined;
    server = []; entry = []; sql = []; kinds = []; rows = 0;
  } else if (tag === "HOT_EXIT" && c !== "0") {
    throw Error(`Fixture failed: ${caseId}`);
  } else if (tag === "HOT_SERVER") {
    server.push(+c);
    if (["Handshake", "PrepareFormationEntry", "DiscoverMemberSeats", "PrepareMemberCredential", "ExchangeMemberCredential"].includes(b)) {
      entry.push(+c);
    }
  } else if (tag === "HOT_SQL") {
    sql.push(+c);
    rows += +d;
    kinds.push(e);
  } else if (tag === "HOT_PROCESS") {
    trace = undefined;
    const key = `${caseId}/${a}`;
    if (!caseId.startsWith("warm_") && names.includes(a) && !seen.has(key)) {
      if (d !== "0") throw Error(`Process failed: ${key}`);
      trace = { caseId, name: a, start: BigInt(b), total: +c, observe: [], http: [], server, entry, sql, sqlKinds: kinds, rows };
      traces.push(trace);
      seen.add(key);
    }
    server = []; entry = []; sql = []; kinds = []; rows = 0;
  } else if (tag === "HOT_CHILD" && trace) {
    if (a === "main" || a === "runtime") trace[a] = BigInt(b);
    else if (a === "observe") trace.observe.push(+b);
    else if (a === "http") trace.http.push(+c);
    else if (a === "render") trace.render = +b;
  } else if (tag === "HOT_NOTICE" && !caseId.startsWith("warm_")) {
    if (a === "native") native.push(+b);
    if (a === "read") readDone.push(+b);
  }
}

const total = (xs: number[]) => xs.reduce((a, b) => a + b, 0);
for (const name of names) {
  const xs = traces.filter((trace) => trace.name === name);
  if (xs.length !== 6 || xs.some((x) => !x.main || !x.runtime || x.main < x.start || x.runtime < x.main || x.server.length !== x.http.length)) {
    throw Error(`Incomplete or inconsistent timing boundaries for ${name}`);
  }
  const stages = [
    xs.map((x) => x.total), xs.map((x) => Number(x.main! - x.start)),
    xs.map((x) => Number(x.runtime! - x.main!)), xs.map((x) => total(x.observe)),
    xs.map((x) => total(x.http)), xs.map((x) => total(x.entry)),
    xs.map((x) => total(x.server)), xs.map((x) => total(x.sql)),
    xs.flatMap((x) => x.render === undefined ? [] : [x.render]),
  ];
  const maxPairDelta = Math.max(...[1, 2, 3].map((i) =>
    Math.abs(xs.find((x) => x.caseId.endsWith(`_${i}_a`))!.total - xs.find((x) => x.caseId.endsWith(`_${i}_b`))!.total)));
  console.log(`| ${name.replace("-", " ")} | ${stages.map(show).join(" | ")} | ${ms(maxPairDelta)} |`);
  const counts = xs.map((x) => {
    const statements = x.sqlKinds.filter((kind) => !["commit", "rollback"].includes(kind));
    const types = Object.fromEntries([...new Set(statements)].sort().map((kind) => [kind, statements.filter((s) => s === kind).length]));
    return JSON.stringify([x.observe.length, x.http.length, x.sql.length, x.sqlKinds.filter((s) => s === "commit").length, x.rows, types]);
  });
  console.log(`counts ${name}: ${[...new Set(counts)].join(" ")}`);
}
for (const [name, xs] of [["native", native], ["read", readDone]] as const) {
  console.log(name, xs.length, [0.5, 0.95, 0.99].map((p) => show([rank(xs, p)])).join(" / "), xs.map(ms).join(" "));
}
if (process.argv[3]) {
  const tls = read(process.argv[3]).slice(1).filter((line) => /^[1-9]/.test(line)).map((line) => line.split(","));
  const handshake = tls.filter((r) => r[1] === "https").map((r) => (+r[4]! - +r[3]!) * 1e9);
  for (const arm of ["http", "https"]) {
    const tcp = tls.filter((r) => r[1] === arm).map((r) => +r[3]! * 1e9);
    console.log(`TCP ${arm} n=${tcp.length} p50/p95/p99 ${[0.5, 0.95, 0.99].map((p) => ms(rank(tcp, p))).join(" / ")}`);
  }
  console.log(`TLS n=${handshake.length} p50/p95/p99 ${[0.5, 0.95, 0.99].map((p) => ms(rank(handshake, p))).join(" / ")}`);
}
