import { join } from "node:path";

const [output, quietBlock, ...timedBlocks] = Bun.argv.slice(2);
const counts = new Map<string, number>();
const samples: string[] = [];
const phases: string[] = [];
const eligibility: string[] = ["block\tcase\tround\tstart_epoch_ms\tend_epoch_ms\teligible"];

for (const [block, directory] of [quietBlock, ...timedBlocks].entries()) {
  const rows = (await Bun.file(join(directory, "samples.tsv")).text()).trim().split("\n");
  const trace = (await Bun.file(join(directory, "phases.tsv")).text()).trim().split("\n");
  const windows = new Map(trace.filter((row) => row.startsWith("window\t")).map((row) => {
    const [, name, round, start, stop] = row.split("\t");
    return [name + ":" + round, { start: Number(start), stop: Number(stop) }];
  }));
  const observations = block === 0 ? [] : (await Bun.file(directory + "-load.tsv").text()).trim()
    .split("\n").map((row) => row.split("\t").slice(0, 3).map(Number));
  const indices = new Map<string, number>();
  for (const row of rows) {
    const [name, round, exit, elapsed] = row.split("\t");
    const key = name + ":" + round;
    const window = windows.get(key);
    let eligible = block === 0;
    if (block !== 0) {
      if (!window) throw new Error("Missing clock for " + key);
      const { start, stop } = window;
      const previous = observations.findLastIndex(([, end]) => end <= start);
      const next = observations.findIndex(([begin]) => begin >= stop);
      eligible = previous >= 0 && next >= previous &&
        observations.slice(previous, next + 1).every(([begin, end, busy], index, span) =>
          busy === 0 && end - begin <= 250 && (index === 0 || begin - span[index - 1][1] <= 250));
      eligibility.push([block, name, round, start, stop, eligible ? 1 : 0].join("\t"));
    }
    if (!eligible) continue;
    const index = counts.get(name) ?? 0;
    counts.set(name, index + 1);
    indices.set(key, index);
    samples.push([name, index, exit, elapsed].join("\t"));
  }
  for (const row of trace.filter((value) => value.startsWith("phase\t"))) {
    const columns = row.split("\t");
    const index = indices.get(columns[1] + ":" + columns[2]);
    if (index === undefined) continue;
    columns[2] = String(index);
    phases.push(columns.join("\t"));
  }
}
for (const [name, rows] of [["node", samples], ["node-phases", phases], ["node-eligibility", eligibility]] as const) {
  await Bun.write(join(output, name + ".tsv"), rows.join("\n") + "\n");
}
for (const [name, count] of counts) console.log(name, count);
