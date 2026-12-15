import { readFileSync } from "node:fs";

type Loop = { calls: number; sql: number; rows: number; reads: number; historyRows: number; bytes: number; cpu: number };
const files = process.argv.slice(2);
if (!files.length) throw Error("Usage: bun summarize.ts COHORT.txt ...");
const median = (samples: number[]) => {
  const values = samples.toSorted((a, b) => a - b);
  const middle = Math.floor(values.length / 2);
  return values.length % 2 ? values[middle] : (values[middle - 1] + values[middle]) / 2;
};

console.log("Cohort | loop | calls/s | SQL/s | returned rows/s | history reads/s | Event rows/s | Event DataRow MiB/s | CPU ms/s");
for (const file of files) {
  const totals = new Map<string, Loop>();
  let mode = "";
  let start = { bytes: 0, rows: 0, rowBytes: 0 };
  let duration = 0;
  let processCpu = 0;
  let wire = { bytes: 0, rows: 0, rowBytes: 0 };
  let active = false;
  let passed = false;
  const foreground = new Map<string, number[]>();
  for (const line of readFileSync(file, "utf8").split("\n")) {
    const [event, label, a, b, c, d, e] = line.split(" ");
    if (event === "EXIT") passed = label === "0";
    if (line.startsWith("test result: ok.")) passed = true;
    if (event === "IDLE_BEGIN") {
      mode = label;
      start = { bytes: Number(a), rows: Number(b), rowBytes: Number(c) };
      active = true;
    }
    if (event === "IDLE_END") {
      active = false;
      duration = Number(a) / 1e9;
      processCpu = Number(b) / 1e6;
      wire = { bytes: Number(c) - start.bytes, rows: Number(d) - start.rows, rowBytes: Number(e) - start.rowBytes };
    }
    if (event === "IDLE_FOREGROUND") {
      const samples = foreground.get(a) ?? [];
      if (c === "0") samples.push(Number(b) / 1e6);
      foreground.set(a, samples);
    }
    if (active && ["IDLE_SQL", "IDLE_HISTORY", "IDLE_CPU"].includes(event)) {
      const current = totals.get(label) ?? { calls: 0, sql: 0, rows: 0, reads: 0, historyRows: 0, bytes: 0, cpu: 0 };
      if (event === "IDLE_SQL") {
        current.sql++;
        current.rows += Number(b);
      }
      if (event === "IDLE_HISTORY") {
        current.reads++;
        current.historyRows += Number(a);
        current.bytes += Number(b);
      }
      if (event === "IDLE_CPU") {
        current.calls++;
        current.cpu += Number(a);
      }
      totals.set(label, current);
    }
  }
  if (!passed || !duration) {
    console.log(`EXCLUDED ${file.split("/").at(-1)}: incomplete cohort`);
    continue;
  }
  const rate = (value: number, scale = 1) => (value / duration / scale).toFixed(3);
  const dataUnit = 1024 * 1024;
  for (const [loop, m] of [...totals.entries()].toSorted()) {
    console.log(`${mode} | ${loop} | ${rate(m.calls)} | ${rate(m.sql)} | ${rate(m.rows)} | ${rate(m.reads)} | ${rate(m.historyRows)} | ${rate(m.bytes, dataUnit)} | ${rate(m.cpu, 1e6)}`);
    if (m.reads > 0) {
      const perCall = m.calls ? `${(m.reads / m.calls).toFixed(3)} replays/completed call; ` : "";
      console.log(`  ${perCall}${(m.historyRows / m.reads).toFixed(0)} rows/replay`);
    }
  }
  const statements = [...totals.values()].reduce((total, loop) => total + loop.sql, 0);
  console.log(`  SQL/s ${rate(statements)}; wire rows/s ${rate(wire.rows)}; wire DataRow MiB/s ${rate(wire.rowBytes, dataUnit)}; wire total MiB/s ${rate(wire.bytes, dataUnit)}; Server fixture process CPU ms/s ${rate(processCpu)}`);
  for (const [op, times] of foreground) {
    console.log(`  foreground ${op}: n=${times.length}; median ${median(times).toFixed(3)} ms; max ${Math.max(...times).toFixed(3)} ms; >=400 ms: ${times.filter(time => time >= 400).length}`);
  }
}
