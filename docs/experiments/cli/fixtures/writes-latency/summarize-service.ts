const [samplesPath, phasesPath] = Bun.argv.slice(2);
const samples = new Map<string, number>();
for (const row of (await Bun.file(samplesPath).text()).trim().split("\n")) {
  const [name, round, exit, ns] = row.split("\t");
  if (Number(round) > 0 && exit === "0") samples.set(name + ":" + round, Number(ns) / 1e6);
}
const phases = new Map<string, {verbs: string[]; ms: number}>();
for (const row of (await Bun.file(phasesPath).text()).trim().split("\n")) {
  const [label, name, round, verb, , ns] = row.split("\t");
  const key = name + ":" + round;
  if (label !== "phase" || !samples.has(key)) continue;
  const data = phases.get(key) ?? {verbs: [], ms: 0};
  data.verbs.push(verb);
  data.ms += Number(ns) / 1e6;
  phases.set(key, data);
}
const median = (values: number[]) => {
  values.sort((a, b) => a - b);
  return ((values[Math.floor((values.length - 1) / 2)] + values[Math.floor(values.length / 2)]) / 2).toFixed(2);
};
console.log("case\twarm_n\tlaunchctl_count_range\tlaunchctl_p50_ms\tremaining_p50_ms\tverbs");
for (const name of new Set([...samples.keys()].map((key) => key.split(":")[0]))) {
  const rows = [...samples.entries()].filter(([key]) => key.startsWith(name + ":"))
    .map(([key, elapsed]) => ({elapsed, ...phases.get(key)}));
  if (rows.some((row) => row.verbs === undefined)) throw new Error("Missing trace for " + name);
  const counts = rows.map((row) => row.verbs!.length);
  console.log([name, rows.length, Math.min(...counts) + "–" + Math.max(...counts),
    median(rows.map((row) => row.ms!)), median(rows.map((row) => row.elapsed - row.ms!)),
    [...new Set(rows.flatMap((row) => row.verbs!))].join(",")].join("\t"));
}
