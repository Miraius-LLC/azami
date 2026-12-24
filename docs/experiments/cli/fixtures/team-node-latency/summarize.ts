import { readFileSync, writeFileSync } from "node:fs";
import { basename } from "node:path";

type Group = { values: number[]; early: number[]; late: number[]; exit: string; notes: Set<string> };
const median = (values: number[]) =>
  (values[Math.floor((values.length - 1) / 2)] + values[Math.floor(values.length / 2)]) / 2;
const rank = (values: number[], p: number) => values[Math.ceil(values.length * p) - 1];
const ms = (value: number) => value.toFixed(3);
const [revision, ...files] = process.argv.slice(2);
const rows: string[][] = [];
const planSamples = ["query\tindex\tgeneric\tcustom\trows\tplanning_ms\texecution_ms"];
for (const file of files) {
  const groups = new Map<string, Group>();
  const attempts = new Map<string, number>();
  const reference = basename(file).includes("reference");
  let sql: { planning: number; execution: number; rows: number } | undefined;
  let privatePlan = false;
  let planLines: string[] = [];
  for (const line of readFileSync(file, "utf8").split("\n")) {
    if (line === "[") {
      privatePlan = true;
      planLines = [line];
      continue;
    }
    if (privatePlan) {
      planLines.push(line);
      if (line === "]") {
        const plan = JSON.parse(planLines.join("\n"))[0];
        sql = {
          planning: plan["Planning Time"], execution: plan["Execution Time"],
          rows: plan.Plan["Actual Rows"],
        };
        privatePlan = false;
      }
      continue;
    }
    const pg = line.match(/^(inventory|suffix|seat-discovery|named-team-miss)\|(\d+)\|(\d+)\|(\d+)$/);
    const [name, index, exit, ns, code, connections, rpcs] = line.split("\t");
    const record = (name: string, exit: string, number: number, notes: string, trialIndex?: number) => {
      const key = [name, exit].join("\t");
      const group = groups.get(key) ?? { values: [], early: [], late: [], exit, notes: new Set<string>() };
      group.values.push(number);
      if (trialIndex !== undefined) (trialIndex < 10 ? group.early : group.late).push(number);
      if (notes) group.notes.add(notes);
      groups.set(key, group);
      attempts.set(name, (attempts.get(name) ?? 0) + 1);
    };
    if (sql && pg) {
      const [, query, sequence, generic, custom] = pg;
      planSamples.push([query, sequence, generic, custom, sql.rows, sql.planning, sql.execution].join("\t"));
      const group = Number(sequence) <= 5 ? "1-5" : "6-12";
      const plan = Number(generic) > 0 ? "generic used" : "custom only";
      record(`sql-${query}-${group}-execution`, "0", sql.execution, `${plan}; rows=${sql.rows}; g/c=${generic}/${custom}`);
      record(`sql-${query}-${group}-planning`, "0", sql.planning, "");
      sql = undefined;
    } else if (name === "phase-node-add" && Number(index) >= 0) {
      record("phase-admin-add-launch-to-code", "0", Number(exit)/1e3, "PTY phases include terminal I/O");
      record("phase-admin-add-code-to-phrase", "0", Number(ns)/1e3, "one preview call and stdin wait");
      record("phase-admin-add-phrase-to-exit", "0", Number(code)/1e3, "one decision call and stdin wait");
    } else if (/^[a-z][a-z-]+$/.test(name) && /^-?\d+$/.test(index) && /^-?\d+$/.test(exit) &&
               /^\d+$/.test(ns) && (reference || Number(index) >= 0)) {
      record(name, exit, Number(ns)/1e6, [
        code === "-" ? "" : code, connections === undefined ? "" : `connections/RPC=${connections}/${rpcs}`,
      ].filter(Boolean).join(" "), reference ? undefined : Number(index));
    }
  }
  for (const [key, group] of groups) {
    const [name] = key.split("\t");
    const sorted = group.values.sort((a, b) => a-b);
    const p50 = median(sorted), p95 = rank(sorted, .95);
    const sqlOrPhase = name.startsWith("sql-") || name.startsWith("phase-");
    const rating = reference ? "reference"
      : sqlOrPhase ? "component"
      : p50 >= 500 || p95 >= 500 ? "red" : p95 >= 100 ? "yellow" : "";
    rows.push([
      basename(file), name, group.exit, String(sorted.length), String(attempts.get(name)),
      ms(p50), ms(p95), ms(rank(sorted,.99)), ms(sorted[0]), ms(sorted.at(-1)!),
      rating, revision, [...group.notes].join("; "),
      [group.early, group.late].map(values => values.length ? ms(median(values.sort((a,b) => a-b))) : "-").join("/"),
    ]);
  }
}
console.log(["cohort","case","exit","n","attempts","p50_ms","p95_ms","p99_ms","min_ms","max_ms","threshold","revision","details","block_p50_ms"].join("\t"));
for (const row of rows) console.log(row.join("\t"));

if (process.env.AZAMI_PLAN_SAMPLES_OUT) {
  writeFileSync(process.env.AZAMI_PLAN_SAMPLES_OUT, planSamples.join("\n") + "\n");
}
