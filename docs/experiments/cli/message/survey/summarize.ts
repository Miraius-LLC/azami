const [privateOutput, evidence] = Bun.argv.slice(2);
if (!privateOutput || !evidence) throw new Error("Usage: bun summarize.ts PRIVATE_OUTPUT EVIDENCE");
const rows = ["condition\tcohort\tcase\tindex\texit\tms\trows\tdiagnostic"];
const splits = new Map<string, number[][]>();
const add = (caseName: string, values: number[]) => {
  const prior = splits.get(caseName) ?? [];
  prior.push(values);
  splits.set(caseName, prior);
};
const text = (path: string) => Bun.file(privateOutput + "/" + path).text();
const archivedLines = async (path: string) => {
  const file = Bun.file(privateOutput + "/" + path);
  return await file.exists() ? (await file.text()).trimEnd().split("\n") : [];
};
const blocks = ["live", "write-a", "delivery-a", "write-b", "delivery-b", "plans"];
const clockBounds = ["cohort\tstage\tusable_rounds\tlower_ms\tupper_ms"];
const evidenceConditions = ["block\tstart_utc\tend_utc\tstart_load\tend_load\texit"];
for (const block of blocks) {
  const fields = await Promise.all(
    ["start", "end", "start-load", "end-load", "timed-status"].map(async key => {
      try { return (await text(block + "." + key)).trim(); }
      catch { return "unrecorded"; }
    }),
  );
  evidenceConditions.push([block, ...fields].join("\t"));
}
for (const cohort of ["a", "b"]) {
  const offsets: [number, number][] = [];
  for (const stage of ["before", "after"]) {
    const points = (await archivedLines("delivery-" + cohort + "-clock-" + stage + ".tsv"))
      .slice(1).map(row => row.split("\t").map(Number)).filter(row => row[0] >= 2);
    const lower = Math.max(...points.map(point => point[2]));
    const upper = Math.min(...points.map(point => point[3]));
    if (points.length && lower <= upper) offsets.push([lower, upper]);
    clockBounds.push([cohort, stage, points.length, points.length ? lower : "-",
      points.length ? upper : "-"].join("\t"));
  }
  const midpoint = offsets.length === 2
    ? (Math.min(...offsets.map(bound => bound[0])) + Math.max(...offsets.map(bound => bound[1]))) / 2
    : undefined;
  for (const name of ["member", "message"]) {
    const samples = (await archivedLines(name + "-" + cohort + ".tsv")).slice(1);
    for (const row of samples) {
      const [, label, index, exit, ns, , count, diagnostic] = row.split("\t");
      rows.push(["live", cohort, label, index, exit, Number(ns) / 1e6, count, diagnostic].join("\t"));
    }
  }
  for (const kind of ["write", "delivery"]) {
    let sampleIndex = -1;
    let sampleExit = -1;
    const log = await archivedLines(kind + "-" + cohort + ".log");
    const diagnoses = new Map<string, string>();
    const triggerDuration = new Map<string, number>();
    for (const line of log) {
      const [field, label, index, , diagnostic] = line.split("\t");
      if (field === "failure" && diagnostic?.startsWith('Some("')) {
        diagnoses.set(label + ":" + index, diagnostic.slice(6, -2));
      }
    }
    for (const line of log) {
      const [field, label, ...values] = line.split("\t");
      if (field === "sample") {
        const [index, exit, ns] = values;
        sampleIndex = Number(index);
        sampleExit = Number(exit);
        if (label === "delivery-read-start" && sampleExit === 0) {
          triggerDuration.set(index, Number(ns) / 1e6);
        }
        rows.push([kind, cohort, label, index, exit, Number(ns) / 1e6, "-", diagnoses.get(label + ":" + index) ?? "-"].join("\t"));
      } else if (field === "phase") {
        const [index, ms] = values;
        rows.push([kind, cohort, label + "-raw", index, 0, ms, "-", "-"].join("\t"));
        if (midpoint !== undefined) {
          const acceptedToModel = Number(ms) + midpoint;
          rows.push([kind, cohort, label, index, 0, acceptedToModel, "-", "-"].join("\t"));
          const total = triggerDuration.get(index);
          if (total !== undefined) {
            rows.push([kind, cohort, "trigger-to-accept", index, 0, total - acceptedToModel, "-", "-"].join("\t"));
          }
        }
      } else if (field === "sql" && sampleIndex >= 2 && sampleExit === 0) {
        add(label, values.map(Number));
      }
    }
  }
}
const baseRows = rows.slice(1).map(row => row.split("\t"));
function percentile(values: number[], p: number) {
  const sorted = values.slice().sort((a,b) => a-b);
  if (!sorted.length) return "-";
  const value = p === 0.5
    ? (sorted[Math.floor((sorted.length - 1) / 2)] + sorted[Math.floor(sorted.length / 2)]) / 2
    : sorted[Math.ceil(p * sorted.length) - 1];
  return value.toFixed(2);
}
const summary = ["condition\tcase\tcohort\tattempts\tsuccesses\texit_counts\tp50_ms\tp95_ms\tmax_ms"];
const keys = new Set(baseRows.map(([condition, , label]) => condition + "\t" + label));
for (const key of keys) {
  const [condition, label] = key.split("\t");
  for (const cohort of ["a", "b", "pooled"]) {
    const trials = baseRows.filter(row => row[0] === condition && row[2] === label &&
      (cohort === "pooled" || row[1] === cohort) && Number(row[3]) >= 2);
    const exits = new Map<string, number>();
    for (const row of trials) exits.set(row[4], (exits.get(row[4]) ?? 0) + 1);
    const valid = trials.filter(row => row[4] === "0").map(row => Number(row[5]));
    summary.push([condition, label, cohort, trials.length, valid.length,
      [...exits].map(([exit, n]) => exit + "=" + n).join(","), percentile(valid, 0.5),
      percentile(valid, 0.95), percentile(valid, 1)].join("\t"));
  }
}
const phases = ["case\tsuccesses\trpc_p50_count\tdb_p50_exchanges\tp50_decoded_rows\tp50_rpc_sum_ms\tp50_sql_sum_ms"];
for (const [label, samples] of splits) {
  const columns = [0,1,2,3,4].map(i => percentile(samples.map(row => row[i] / (i >= 3 ? 1e6 : 1)), 0.5));
  phases.push([label, samples.length, ...columns].join("\t"));
}
const transport = (await archivedLines("transport.tsv")).slice(1)
  .map(row => row.split("\t")).filter(row => row.length === 10 && Number(row[1]) >= 2);
const transportSummary = ["condition\tattempts\tsuccesses\tconnections\tmetric\tp50_ms\tp95_ms"];
for (const mode of ["fresh", "reused"]) {
  const trials = transport.filter(row => row[0] === mode);
  const valid = trials.filter(row => row[2] === "0");
  for (const [name, metric] of [
    ["dns", (r: string[]) => Number(r[5])],
    ["tcp", (r: string[]) => Math.max(0, Number(r[6]) - Number(r[5]))],
    ["tls", (r: string[]) => Math.max(0, Number(r[7]) - Number(r[6]))],
    ["post-handshake-to-first-byte", (r: string[]) => Number(r[8]) - Number(r[7])],
    ["total", (r: string[]) => Number(r[9])],
  ] as const) {
    const values = valid.map(row => metric(row) * 1000);
    transportSummary.push([mode, trials.length, valid.length,
      valid.reduce((sum, row) => sum + Number(row[4]), 0), name,
      percentile(values, 0.5), percentile(values, 0.95)].join("\t"));
  }
}
for (const [file, data] of Object.entries({
  "samples.tsv": rows, "summary.tsv": summary, "phases.tsv": phases,
  "conditions.tsv": evidenceConditions, "transport-summary.tsv": transportSummary,
  "clock-bounds.tsv": clockBounds,
})) {
  await Bun.write(evidence + "/" + file, data.join("\n") + "\n");
}
