import { readFileSync } from "node:fs";
const rank = (samples: number[], p: number) =>
  [...samples].sort((a, b) => a - b)[Math.ceil(samples.length * p) - 1]!;
const ms = (ns: number) => (ns / 1e6).toFixed(2);
const stages = new Map<string, Map<string, number[]>>();
for (const file of process.argv.slice(2)) {
  let sample = "";
  let polls: number[] = [];
  let swap = 0;
  let prepares = 1;
  for (const line of readFileSync(file, "utf8").split("\n")) {
    const [tag, cohort, ...rest] = line.split(" ");
    if (tag === "WATCH_CASE") { sample = rest[0]!; polls = []; swap = 0; prepares = 1; }
    else if (tag === "WATCH_POLL") polls.push(+rest[0]!);
    else if (tag === "WATCH_SWAP") swap = +cohort!;
    else if (tag === "WATCH_PREPARES") prepares = +rest[0]!;
    else if (tag === "WATCH_EXIT" && rest[1] !== "0") throw Error(`Fixture failed: ${sample}`);
    else if (tag === "WATCH_SAMPLE" && !sample.startsWith("warm_")) {
      const [empty, start, commit, writer, found, wait, read] = rest.map(Number) as [number, number, number, number, number, number, number];
      if (empty !== polls.length || start > commit || commit > writer || commit > found || found > wait || wait > read) {
        throw Error(`Invalid markers: ${sample}`);
      }
      const lastPoll = polls.at(-1)!;
      const row = [empty + 1, prepares, writer - start, found - commit, found - writer,
        wait - writer, read - writer, read - wait, found - lastPoll, swap];
      if (!stages.has(cohort!)) stages.set(cohort!, new Map());
      stages.get(cohort!)!.set(sample, row);
    }
  }
}
for (const [cohort, arms] of stages) {
  if (arms.size !== 6) throw Error(`Incomplete cohort: ${cohort}`);
  const values = [...arms.values()];
  const range = (i: number) => [...new Set(values.map((v) => v[i]))].join(",");
  const metrics = values[0]!.slice(2).map((_, i) => ms(rank(values.map((v) => v[i + 2]!), 0.5)));
  const tails = [0.95, 0.99].map((p) => ms(rank(values.map((v) => v[5]!), p)));
  const delta = Math.max(...[1, 2, 3].map((i) =>
    Math.abs(arms.get(`${cohort}_${i}_a`)![5]! - arms.get(`${cohort}_${i}_b`)![5]!)));
  console.log([cohort, range(0), range(1), ...metrics, ...tails, ms(delta)].join(" | "));
}
