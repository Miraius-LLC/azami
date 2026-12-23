import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { isDeepStrictEqual } from "node:util";

const [input, output] = Bun.argv.slice(2);
if (!input || !output) throw Error("Expected cohort directory and output prefix");
const cases = ["A1", "B1", "B2", "A2"];
let expected: unknown;
type Sample = { ns: number; statements: number; transactions: number; exchanges: number };
const samples = new Map<string, Sample[]>();
const records: string[] = [];
const pointSelects: string[] = [];
for (const cohort of cases) {
  const read = (name: string) => readFileSync(join(input, cohort, name), "utf8");
  if (read("exit").trim() !== "0") throw Error(`Unsuccessful cohort ${cohort}`);
  const result = new Map<string, number>();
  for (const line of read("probe.log").split("\n")) {
    const match = /\bMESSAGE_RESULT (\S+) (\d+) (\{.*\})$/.exec(line);
    if (!match) continue;
    const [, id, ns, raw] = match;
    const json = JSON.parse(raw);
    const submission = json.result;
    const command = submission.command_id;
    if (typeof command !== "string" || submission.message_id !== `message:${command}` ||
        !Number.isSafeInteger(submission.accepted_unix_ms) || submission.accepted_unix_ms <= 0 ||
        typeof submission.lookup_command !== "string" || !submission.lookup_command.includes(command)) {
      throw Error(`Unexpected receipt identity in ${cohort}/${id}`);
    }
    submission.command_id = "generated";
    submission.message_id = "message:generated";
    submission.accepted_unix_ms = 1;
    submission.lookup_command = submission.lookup_command.replaceAll(command, "generated");
    if (expected === undefined) expected = json;
    else if (!isDeepStrictEqual(expected, json)) throw Error(`Changed JSON in ${cohort}/${id}`);
    if (result.has(id)) throw Error(`Duplicate result ${cohort}/${id}`);
    result.set(id, +ns);
  }
  const rows = [];
  for (const line of read("census-samples.tsv").trimEnd().split("\n").slice(1)) {
    const [id, exit, statements, , begins, commits, rollbacks, exchanges, connections, rpcs, pipeline] =
      line.split("\t");
    const ns = result.get(id);
    if (ns === undefined || exit !== "0" || begins !== commits || rollbacks !== "0" ||
        connections !== "1" || rpcs !== "2" || pipeline !== "0") {
      throw Error(`Invalid sample ${cohort}/${id}`);
    }
    records.push([cohort, id, ns, statements, begins, exchanges, connections, rpcs].join("\t"));
    if (!id.startsWith("00/")) rows.push({ ns, statements: +statements, transactions: +begins, exchanges: +exchanges });
  }
  if (rows.length !== 10 || result.size !== 11) throw Error(`Expected ten samples and one warm-up: ${cohort}`);
  const point = read("census-shapes.tsv").split("\n").filter(line =>
    line.includes("FROM azami_ledger_events AS candidate WHERE run_id = $1 AND event_id = $2"));
  pointSelects.push([cohort, point.reduce((total, line) => total + Number(line.split("\t")[1]), 0)].join("\t"));
  samples.set(cohort, rows);
}
samples.set("A", [...samples.get("A1")!, ...samples.get("A2")!]);
samples.set("B", [...samples.get("B1")!, ...samples.get("B2")!]);
const range = (values: number[]) => {
  const low = Math.min(...values);
  const high = Math.max(...values);
  return low === high ? String(low) : `${low}–${high}`;
};
const summary: string[] = [];
for (const [label, rows] of samples) {
  const ordered = rows.map(row => row.ns / 1e6).sort((x, y) => x - y);
  const middle = ordered.length / 2;
  const median = (ordered[middle - 1] + ordered[middle]) / 2;
  const p95 = ordered[Math.ceil(0.95 * ordered.length) - 1];
  summary.push([label, rows.length, range(rows.map(row => row.statements)), range(rows.map(row => row.transactions)),
    range(rows.map(row => row.exchanges)), ordered[0].toFixed(3), median.toFixed(3),
    p95.toFixed(3), ordered.at(-1)!.toFixed(3)].join("\t"));
}
writeFileSync(`${output}-samples.tsv`, "cohort\tsample\tprocess_ns\tsql\ttransactions\tpg_exchanges\tserver_connections\trpcs\n" + records.join("\n") + "\n");
writeFileSync(`${output}-summary.tsv`, "cohort\tsamples\tsql\ttransactions\tpg_exchanges\tmin_ms\tp50_ms\tp95_ms\tmax_ms\n" + summary.join("\n") + "\n");
writeFileSync(`${output}-placement-selects.tsv`, "cohort\tplacement_selects\n" + pointSelects.join("\n") + "\n");
writeFileSync(`${output}-normalized-output.json`, JSON.stringify(expected, null, 2) + "\n");
