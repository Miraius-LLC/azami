// Summarize the stable numeric journal. Exclude warm-ups and failed samples.
const journal = await Bun.file(process.argv[2]).text();
type Sample = {
  cohort: string;
  id: string;
  arm: string;
  ms?: number;
  rpc?: number;
  sql?: number;
  cpu?: number;
};
let sample: Sample | undefined;
const samples: Sample[] = [];
for (const line of journal.split("\n")) {
  const [kind, cohort, ...data] = line.split(" ");
  if (kind === "WATCH_CASE") {
    sample = { cohort, id: data[0], arm: data[1] };
  } else if (sample && kind === "WATCH_SAMPLE") {
    const [, commit, , , , body] = data.map(Number);
    sample.ms = (body - commit) / 1e6;
  } else if (sample && kind === "WATCH_IDLE") {
    const [, rpc, statements, commits, rollbacks] = data.map(Number);
    sample.rpc = rpc;
    sample.sql = statements + 2 * (commits + rollbacks);
  } else if (sample && kind === "WATCH_CPU") {
    sample.cpu = Number(data[1]);
  } else if (sample && kind === "WATCH_EXIT") {
    if (data.at(-1) === "0" && !sample.id.includes("_warm_")) samples.push(sample);
    sample = undefined;
  }
}

const cohorts = [...new Set(samples.map(s => s.cohort))];
const select = (cohort: string, stage: string, arm?: string) =>
  samples.filter(s => s.cohort === cohort && s.id.includes(stage) && (!arm || s.arm === arm));
const pct = (values: number[], p: number) => {
  const sorted = values.toSorted((a, b) => a - b);
  return sorted[Math.ceil(p * sorted.length) - 1];
};
function spread(items: Sample[], metric: keyof Sample) {
  const values = items.map(s => s[metric]).filter((v): v is number => typeof v === "number");
  if (!values.length) return "Not measured";
  const tail = [0.50, 0.95, 0.99].map(p => pct(values, p).toFixed(1)).join(" / ");
  return tail + " (" + values.length + ")";
}
for (const cohort of cohorts) {
  const a = select(cohort, "_ab_", "a");
  const b = select(cohort, "_ab_", "b");
  const aa = select(cohort, "_aa_");
  const fields: (keyof Sample)[] = cohort.startsWith("idle") ? ["rpc", "sql"]
    : cohort.startsWith("cpu") ? ["cpu"] : ["ms"];
  for (const metric of fields) {
    const range = aa.map(s => Number(s[metric])).sort((x, y) => x - y);
    print(cohort, metric, [range.at(0), range.at(-1)].map(v => v?.toFixed(1)).join("–"),
      spread(a, metric), spread(b, metric));
  }
}
function print(...cells: string[]) {
  console.log("| " + cells.join(" | ") + " |");
}
