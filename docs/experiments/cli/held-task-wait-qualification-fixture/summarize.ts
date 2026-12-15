// Summarize successful complete A/A and A/B pairs with nearest-rank percentiles.
type Arm = { a?: number; b?: number; aa1?: number; aa2?: number };
const cohorts = new Map<string, Map<string, Arm>>();
let key = "";
let cohort = "";
let metric: number | undefined;

for (const line of (await Bun.file(process.argv[2]).text()).split("\n")) {
  const [mark, group, ...columns] = line.split(/\s+/);
  switch (mark) {
    case "WATCH_CASE":
      cohort = group;
      key = columns[0];
      metric = undefined;
      break;
    case "WATCH_SAMPLE": {
      if (cohort.startsWith("cpu-")) break;
      const [, commit, , , , body] = columns.map(Number);
      metric = (body - commit) / 1e6;
      break;
    }
    case "WATCH_CPU": {
      const [nanos, cpu] = columns.map(Number);
      metric = cpu / (nanos / 1e9);
      break;
    }
    case "WATCH_DRAIN":
      metric = Number(columns[0]) / 1e6;
      break;
    case "WATCH_FOREGROUND":
      if (cohort.startsWith("capacity-")) metric = Number(columns[0]) / 1e6;
      break;
    case "WATCH_EXIT": {
      if (columns.at(-1) !== "0" || metric === undefined) break;
      const match = key.match(/_(aa|ab)_(\d+)_(1|2|a|b)$/);
      if (!match) break;
      const [, stage, id, arm] = match;
      const pairs = cohorts.get(cohort) ?? new Map<string, Arm>();
      const pair = pairs.get(id) ?? {};
      if (stage === "aa") {
        if (arm === "1") pair.aa1 = metric;
        else pair.aa2 = metric;
      } else if (arm === "a") {
        pair.a = metric;
      } else {
        pair.b = metric;
      }
      cohorts.set(cohort, pairs.set(id, pair));
      break;
    }
  }
}

function quantile(values: number[], p: number) {
  if (values.length === 0) return null;
  const sorted = values.toSorted((a, b) => a - b);
  return sorted[Math.ceil(p * sorted.length) - 1];
}

for (const [cohort, samples] of cohorts) {
  const pairs = Array.from(samples.values());
  const aa = pairs.flatMap(({ aa1, aa2 }) =>
    aa1 === undefined || aa2 === undefined ? [] : [Math.abs(aa2 - aa1)],
  );
  const ab = pairs.flatMap(({ a, b }) =>
    a === undefined || b === undefined ? [] : [[a, b]],
  );
  const a = ab.map(([entry]) => entry);
  const b = ab.map(([, entry]) => entry);
  const difference = ab.map(([base, candidate]) => candidate - base);
  const percentiles = (values: number[]) =>
    [0.5, 0.95, 0.99].map(p => quantile(values, p));
  const medianBase = quantile(a, 0.5);
  const medianDifference = quantile(difference, 0.5);
  const aaSpread = quantile(aa, 0.95);
  const cpuGate = cohort.startsWith("cpu-") && aa.length >= 10 && ab.length >= 10 &&
    medianBase !== null && medianDifference !== null && aaSpread !== null
    ? medianDifference <= Math.max(medianBase * 0.1, aaSpread) : null;
  console.log(JSON.stringify({
    cohort,
    unit: cohort.startsWith("cpu-") ? "CPU ms per wall s" : "ms",
    aa: aa.length,
    ab: ab.length,
    aaSpread,
    a: percentiles(a),
    b: percentiles(b),
    medianDifference,
    cpuGate,
  }));
}
