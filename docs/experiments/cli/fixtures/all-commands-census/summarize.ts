import { basename } from "node:path";
import { readFileSync } from "node:fs";

type Sample = {
  duration: number;
  exit: number;
  code: string;
  connections: number;
  rpc: number;
  sql: number;
  implicitBegin: number;
  history: number;
  rows: number;
  locks: number;
};

function median(values: number[]) {
  const sorted = values.toSorted((left, right) => left - right);
  const mid = Math.floor(sorted.length / 2);
  return sorted.length % 2 === 0 ? (sorted[mid - 1] + sorted[mid]) / 2 : sorted[mid];
}

for (const file of Bun.argv.slice(2)) {
  const counters = new Map<string, Pick<Sample, "sql" | "implicitBegin" | "history" | "rows" | "locks">>();
  const samples = new Map<string, Sample[]>();
  for (const line of readFileSync(file, "utf8").trim().split("\n")) {
    const [kind, tag, ...fields] = line.split(/\s+/u);
    if (!["SERVER", "SAMPLE"].includes(kind)) continue;
    const [round, name] = tag.split(":");
    if (round === "0") continue;
    const counts = counters.get(tag) ?? { sql: 0, implicitBegin: 0, history: 0, rows: 0, locks: 0 };
    if (kind === "SERVER") {
      const [target, statement, rows] = fields;
      if (target === "sqlx::query") {
        counts.sql += 1;
        if (statement === "COMMIT" || statement === "ROLLBACK") counts.implicitBegin += 1;
        if (statement === "BEGIN") counts.implicitBegin -= 1;
      }
      if (target === "census_history") {
        counts.history += 1;
        counts.rows += Number(rows);
      }
      if (target === "census_lock") counts.locks += 1;
      counters.set(tag, counts);
    } else {
      const [duration, exit, code, connections, rpc] = fields;
      const sample = { duration: Number(duration), exit: Number(exit), code, connections: Number(connections),
        rpc: Number(rpc), ...counts };
      const group = samples.get(name) ?? [];
      group.push(sample);
      samples.set(name, group);
    }
  }
  console.log(`COHORT ${basename(file)}`);
  console.log("case\tok\tattempted\tmedian_ms\tmax_ms\tconnections\tRPC/HTTP\tSQL_logged\tSQL_with_BEGIN\thistory_reads\thistory_rows\twriter_locks\tfailures");
  const out = [];
  for (const [name, group] of samples) {
    const passed = group.filter((sample) => sample.exit === 0);
    const timings = passed.map((sample) => sample.duration / 1e6);
    const p50 = timings.length ? median(timings) : -1;
    const maximum = timings.length ? Math.max(...timings) : -1;
    const range = (key: keyof Sample) => {
      const values = passed.map((sample) => key === "implicitBegin"
        ? sample.sql + Math.max(0, sample.implicitBegin)
        : Number(sample[key]));
      if (values.length === 0) return "NA";
      const [min, max] = [Math.min(...values), Math.max(...values)];
      return min === max ? String(min) : `${min}–${max}`;
    };
    const failures = [...new Set(group.filter((sample) => sample.exit !== 0).map(({ exit, code }) => `${exit}:${code}`))].join(",");
    out.push({ p50, fields: [
      name, passed.length, group.length, p50.toFixed(2), maximum.toFixed(2),
      ...(["connections", "rpc", "sql", "implicitBegin", "history", "rows", "locks"] as const).map(range), failures || "-",
    ] });
  }
  for (const row of out.toSorted((a, b) => b.p50 - a.p50)) console.log(row.fields.join("\t"));
}
