import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const [directory, output] = Bun.argv.slice(2);
if (!directory || !output) throw Error("Expected a run directory and TSV output prefix");
const read = (name: string) => readFileSync(join(directory, name), "utf8");
const rows = new Map<string, {
  status: number; connections: number; rpcs: number; methods: string[];
  sql: string[]; exchanges: number; complete: number; markers: number; pipelined: number;
}>();
const methods = new Map<string, string[]>();
for (const line of read("probe.log").split("\n")) {
  const rpc = /\bCENSUS_RPC (\S+) (\S+)$/.exec(line);
  if (rpc) {
    if (!methods.has(rpc[1])) methods.set(rpc[1], []);
    methods.get(rpc[1])!.push(rpc[2].split("/").at(-1)!);
  }
  const sample = /\bCENSUS_SAMPLE (\S+) (-?\d+) (\d+) (\d+)$/.exec(line);
  if (!sample) continue;
  const [, id, status, connections, rpcs] = sample;
  if (rows.has(id)) throw Error(`Duplicate sample ${id}`);
  rows.set(id, {
    status: +status, connections: +connections, rpcs: +rpcs, methods: methods.get(id) ?? [],
    sql: [], exchanges: 0, complete: 0, markers: 0, pipelined: 0,
  });
}
let active = "";
let query: string | undefined;
function closeQuery() {
  if (active && query !== undefined) rows.get(active)!.sql.push(query.trim().replace(/\s+/g, " "));
  query = undefined;
}
for (const line of read("postgres.log").split("\n")) {
  if (/^\s+/.test(line) && query !== undefined) {
    query += " " + line.trim();
    continue;
  }
  closeQuery();
  const sql = /^\d{4}-.+?\[\d+\] LOG:\s+(?:statement|execute [^:]+): (.*)$/.exec(line)?.[1];
  if (!sql) continue;
  const marker = /^SELECT 'azami_census_(begin|end)\/([^']+)'$/.exec(sql);
  if (marker) {
    const [, phase, id] = marker;
    if (phase === "begin" ? active !== "" : active !== id) throw Error(`Misordered PG log markers: ${line}`);
    if (!rows.has(id)) throw Error(`SQL log marker without a completed sample: ${id}`);
    active = phase === "begin" ? id : "";
  } else if (active) {
    query = sql;
  }
}
closeQuery();
if (active) throw Error(`Missing final PG log marker: ${active}`);
for (const line of read("wire.log").split("\n")) {
  if (!line) continue;
  const [kind, id] = line.split(" ", 2);
  const row = rows.get(id);
  if (!row) throw Error(`Wire event without a completed sample: ${line}`);
  if (kind === "MARK") row.markers++;
  else if (kind === "PIPELINED") row.pipelined++;
  else if (kind === "CYCLE") {
    row.exchanges++;
    row.complete += JSON.parse(line.slice(line.indexOf("[", line.indexOf(id) + id.length))).length;
  } else throw Error(`Unexpected wire event: ${line}`);
}

const header = "sample\texit\tstatements_including_control\tstatements_excluding_begin_commit_rollback\tbegins\tcommits\trollbacks\tpg_exchanges\tserver_connections\trpcs\tboundary_activities\trpc_methods";
const samples: string[] = [];
const perCommand = new Map<string, number[][]>();
const shapes = new Map<string, Map<string, number>>();
for (const [id, row] of rows) {
  if (row.markers !== 2 || row.methods.length !== row.rpcs) {
    throw Error(`Incomplete sample ${id}: markers=${row.markers}, RPC markers=${row.methods.length}, RPCs=${row.rpcs}`);
  }
  const [round, command] = id.split("/");
  const starts = row.sql.filter(sql => /^BEGIN\b/i.test(sql)).length;
  const commits = row.sql.filter(sql => /^COMMIT\b/i.test(sql)).length;
  const rollbacks = row.sql.filter(sql => /^ROLLBACK\b/i.test(sql)).length;
  const boundary = Number(starts !== commits + rollbacks || row.pipelined > 0 || row.complete !== row.sql.length);
  const counts = [row.status, row.sql.length, row.sql.length - starts - commits - rollbacks,
    starts, commits, rollbacks, row.exchanges, row.connections, row.rpcs, boundary];
  samples.push([id, ...counts, row.methods.join(",") || "-"].join("\t"));
  if (round === "00") continue;
  if (!perCommand.has(command)) perCommand.set(command, []);
  perCommand.get(command)!.push(counts);
  if (!shapes.has(command)) shapes.set(command, new Map());
  const queries = shapes.get(command)!;
  for (const raw of row.sql) {
    const sql = raw.replace(/^\/\*.*?\*\/\s*/, "");
    if (!/^(BEGIN|COMMIT|ROLLBACK)\b/i.test(sql)) queries.set(sql, (queries.get(sql) ?? 0) + 1);
  }
}
const span = (items: number[]) => {
  const min = Math.min(...items);
  const max = Math.max(...items);
  return min === max ? String(min) : `${min}–${max}`;
};
const summary = [...perCommand].sort().map(([command, counts]) =>
  [command, counts.length, ...counts[0].map((_, index) => span(counts.map(row => row[index])))].join("\t"));
const queries = [...shapes].sort().flatMap(([command, statements]) =>
  [...statements].sort((a, b) => b[1] - a[1]).map(([statement, count]) => [command, count, statement].join("\t")));
writeFileSync(`${output}-samples.tsv`, `${header}\n${samples.join("\n")}\n`);
writeFileSync(`${output}-summary.tsv`, `command\tsamples\t${header.split("\t").slice(1, -1).join("\t")}\n${summary.join("\n")}\n`);
writeFileSync(`${output}-shapes.tsv`, `command\texecutions\tstatement\n${queries.join("\n")}\n`);
