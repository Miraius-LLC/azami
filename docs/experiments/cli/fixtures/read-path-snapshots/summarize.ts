import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
const [root] = Bun.argv.slice(2);
const cohorts = ["A1", "B1", "B2", "A2"];
const read = (cohort: string, file: string) =>
  readFileSync(join(root, cohort, file), "utf8").trim().split("\n");
const output = new Map<string, string>();
const rows: Array<{cohort: string; command: string; elapsed: number; sql: number; tx: number; exchanges: number}> = [];
const variableTimes = new Set(["age_ms", "received_at", "occurred_at", "accepted_unix_ms",
  "delivery_unix_ms", "occurred_at_unix_ms", "started_at_unix_ms"]);
function normalize(key: string, value: unknown) {
  if (value !== null && variableTimes.has(key)) return "<time>";
  if (typeof value !== "string") return value;
  return value.replace(/node:[a-f0-9]{64}/g, "node:<fixture>")
    .replace(/message-write-[a-f0-9]{64}/g, "message-write-<fixture>")
    .replace(/127\.0\.0\.1:[0-9]+/g, "127.0.0.1:<port>")
    .replace(/v1:[a-f0-9]{64}:/g, "v1:<scope>:");
}
const samples = ["cohort\tsample\tsql\ttransactions\tpg_exchanges\tconnections\trpcs\telapsed_ns"];
for (const cohort of cohorts) {
  const timings = new Map<string, [number, string]>();
  for (const line of read(cohort, "probe.log")) {
    const match = /^READ_SAMPLE (\S+) (\d+) (\{.*\})$/.exec(line);
    if (match) timings.set(match[1], [Number(match[2]), JSON.stringify(JSON.parse(match[3]), normalize)]);
  }
  for (const line of read(cohort, "census-samples.tsv").slice(1)) {
    const [id, exit, sql, , tx, , , exchanges, connections, rpcs] = line.split("\t");
    const [round, command] = id.split("/");
    const timing = timings.get(id);
    if (exit !== "0" || !timing) throw Error(`Incomplete sample ${cohort} ${id}`);
    const [elapsed, result] = timing;
    const expected = output.get(command);
    if (expected !== undefined && expected !== result) {
      console.log(`Output mismatch ${cohort} ${id}\n${expected}\n${result}`);
      process.exit(1);
    }
    output.set(command, result);
    samples.push([cohort, id, sql, tx, exchanges, connections, rpcs, elapsed].join("\t"));
    if (round !== "00") rows.push({cohort, command, elapsed, sql: +sql, tx: +tx, exchanges: +exchanges});
  }
}
writeFileSync(join(root, "samples.tsv"), samples.join("\n") + "\n");
writeFileSync(join(root, "normalized-output.json"), JSON.stringify(Object.fromEntries(
  [...output].sort().map(([command, json]) => [command, JSON.parse(json)])), null, 2) + "\n");
const span = (values: number[]) => {
  const min = Math.min(...values), max = Math.max(...values);
  return min === max ? min : `${min}–${max}`;
};
const median = (values: number[]) => {
  const sorted = values.toSorted((a, b) => a - b);
  const lower = Math.floor((sorted.length - 1) / 2);
  const upper = Math.floor(sorted.length / 2);
  return ((sorted[lower] + sorted[upper]) / 2e6).toFixed(3);
};
const quantile = (values: number[], q: number) =>
  (values.toSorted((a, b) => a - b)[Math.ceil(values.length * q) - 1] / 1e6).toFixed(3);
const summary = ["arm\tcommand\tsamples\tsql\ttransactions\tpg_exchanges\tp50_ms\tp95_ms"];
for (const arm of ["A", "B", ...cohorts]) {
  for (const command of [...output.keys()].sort()) {
    const group = rows.filter(row => row.cohort.startsWith(arm) && row.command === command);
    if (group.length !== (arm.length === 1 ? 20 : 10)) throw Error(`Wrong sample count for ${arm} ${command}`);
    const times = group.map(row => row.elapsed);
    summary.push([arm, command, group.length, span(group.map(row => row.sql)),
      span(group.map(row => row.tx)), span(group.map(row => row.exchanges)),
      median(times), quantile(times, 0.95)].join("\t"));
  }
}
writeFileSync(join(root, "summary.tsv"), summary.join("\n") + "\n");
