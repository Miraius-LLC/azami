import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const [directory, output] = Bun.argv.slice(2);
if (!directory || !output) throw Error("Expected run directory and output prefix");
const lines = (file: string) => readFileSync(join(directory, file), "utf8").split("\n");
const normalize = (sql: string) => sql.trim().replace(/\s+/g, " ");
const ledger = new Map<string, number>();
let pid = "", statement = "";
function finalizeStatement() {
  if (statement) {
    const key = `${pid}: ${normalize(statement)}`;
    ledger.set(key, (ledger.get(key) ?? 0) + 1);
  }
  statement = "";
}
for (const line of lines("postgres.log")) {
  if (/^\s+/.test(line) && statement) {
    statement += " " + line.trim();
    continue;
  }
  finalizeStatement();
  const log = /^\d{4}-.+?\[(\d+)\] LOG:\s+(?:statement|execute [^:]+): (.*)$/.exec(line);
  if (log) [, pid, statement] = log;
}
finalizeStatement();
const wire = new Map<string, { kind: string; sql: string[]; commands: string[] }>();
const pipeline = new Set<string>();
for (const line of lines("wire.log")) {
  const cycle = /^PG (\d+:\d+) ([QS]) [ITE] (\{.*\})$/.exec(line);
  if (cycle) {
    if (wire.has(cycle[1])) throw Error(`Duplicate exchange ${cycle[1]}`);
    wire.set(cycle[1], { kind: cycle[2], ...JSON.parse(cycle[3]) });
  }
  if (line.startsWith("PIPELINED ")) pipeline.add(line.split(" ")[1]);
}

type Sample = {
  sql: string[]; exchanges: number; methods: string[]; exit?: number;
  sockets?: number; rpc?: number;
};
const samples = new Map<string, Sample>();
function sample(id: string) {
  if (!samples.has(id)) samples.set(id, { sql: [], exchanges: 0, methods: [] });
  return samples.get(id)!;
}
const counted = new Set<string>();
for (const line of lines("probe.log")) {
  const driver = /\bCENSUS_DRIVER (\S+) (\d+) (\d+) ([QS])$/.exec(line);
  if (driver) {
    const [, id, backend, ordinal, kind] = driver;
    const cycleId = `${backend}:${ordinal}`;
    const cycle = wire.get(cycleId);
    if (!cycle || cycle.kind !== kind || counted.has(cycleId)) throw Error(`Wire cycle mismatch: ${line}`);
    if (cycle.sql.length !== cycle.commands.length) throw Error(`SQL count mismatch in ${cycleId}`);
    counted.add(cycleId);
    const result = sample(id);
    result.exchanges++;
    for (const query of cycle.sql) {
      const sql = normalize(query);
      const key = `${backend}: ${sql}`;
      const occurrences = ledger.get(key) ?? 0;
      if (occurrences < 1) throw Error(`Missing matching PostgreSQL log statement: ${line}: ${sql}`);
      ledger.set(key, occurrences - 1);
      result.sql.push(sql);
    }
  }
  const rpc = /\bCENSUS_RPC (\S+) (\S+)$/.exec(line);
  if (rpc) sample(rpc[1]).methods.push(rpc[2].split("/").at(-1)!);
  const result = /\bCENSUS_SAMPLE (\S+) (-?\d+) (\d+) (\d+)$/.exec(line);
  if (result) {
    const row = sample(result[1]);
    if (row.exit !== undefined) throw Error(`Duplicate sample ${line}`);
    [row.exit, row.sockets, row.rpc] = result.slice(2).map(Number);
  }
}

const samplesTsv = [];
const groups = new Map<string, number[][]>();
const shapes = new Map<string, Map<string, number>>();
for (const [id, row] of samples) {
  if (row.exit === undefined || row.rpc !== row.methods.length) {
    throw Error(`Incomplete sample ${id}`);
  }
  if (!row.exchanges && row.exit === 0 && row.rpc > 0) throw Error(`Missing driver tags in ${id}`);
  const begin = row.sql.filter(sql => /^BEGIN\b/i.test(sql)).length;
  const commit = row.sql.filter(sql => /^COMMIT\b/i.test(sql)).length;
  const rollback = row.sql.filter(sql => /^ROLLBACK\b/i.test(sql)).length;
  const counts = [row.exit, row.sql.length, row.sql.length - begin - commit - rollback,
    begin, commit, rollback, row.exchanges, row.sockets!, row.rpc, Number(pipeline.has(id))];
  samplesTsv.push([id, ...counts, row.methods.join(",") || "-"].join("\t"));
  const [round, command] = id.split("/");
  if (round === "00") continue;
  if (!groups.has(command)) groups.set(command, []);
  groups.get(command)!.push(counts);
  if (!shapes.has(command)) shapes.set(command, new Map());
  const queries = shapes.get(command)!;
  for (const raw of row.sql) {
    const sql = raw.replace(/^\/\*.*?\*\/\s*/, "");
    if (!/^(BEGIN|COMMIT|ROLLBACK)\b/i.test(sql)) queries.set(sql, (queries.get(sql) ?? 0) + 1);
  }
}
const span = (values: number[]) => {
  const min = Math.min(...values), max = Math.max(...values);
  return min === max ? String(min) : `${min}–${max}`;
};
const fields = "exit\tstatements_including_control\tstatements_excluding_begin_commit_rollback\tbegins\tcommits\trollbacks\tpg_exchanges\tserver_connections\trpcs\tpipelining_in_sample";
const summary = [...groups].sort().map(([name, group]) =>
  [name, group.length, ...group[0].map((_, index) => span(group.map(row => row[index])))].join("\t"));
const queries = [...shapes].sort().flatMap(([command, statements]) =>
  [...statements].sort((a, b) => b[1] - a[1]).map(([sql, count]) => [command, count, sql].join("\t")));
writeFileSync(`${output}-samples.tsv`, `sample\t${fields}\trpc_methods\n${samplesTsv.join("\n")}\n`);
writeFileSync(`${output}-summary.tsv`, `command\tsamples\t${fields}\n${summary.join("\n")}\n`);
writeFileSync(`${output}-shapes.tsv`, `command\texecutions\tstatement\n${queries.join("\n")}\n`);
