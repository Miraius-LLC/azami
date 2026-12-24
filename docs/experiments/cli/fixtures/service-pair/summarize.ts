type Sample = {
  name: string;
  pair: number;
  arm: string;
  code: number;
  elapsed: number;
  load: [number, number];
  completion?: number;
  manager: number[];
};

const ms = (ns: string) => Number(ns) / 1e6;
const two = (value: number) => value.toFixed(2);
const median = (values: number[]) => {
  const v = [...values].sort((a, b) => a - b);
  return (v[Math.floor((v.length - 1) / 2)] + v[Math.floor(v.length / 2)]) / 2;
};
const p95 = (values: number[]) => [...values].sort((a, b) => a - b)[Math.ceil(0.95 * values.length) - 1];
const metric = (values: number[]) => values.length ? [two(median(values)), two(p95(values))] : ["-", "-"];
const sum = (values: number[]) => values.reduce((a, b) => a + b, 0);
const [aaWorker, aaServer, abWorker, abServer] = Bun.argv.slice(2);
async function samples(paths: string[]) {
  const results = new Map<string, Sample>();
  for (const path of paths) {
    for (const line of (await Bun.file(path).text()).trim().split("\n")) {
      if (!line) continue;
      const [type, name, pair, arm, a, b, c, d] = line.split("\t");
      const key = [name, pair, arm].join(":");
      if (type === "sample") {
        if (results.has(key)) throw Error("Duplicate " + key);
        results.set(key, {name, pair: Number(pair), arm, code: Number(a), elapsed: ms(b),
          load: [Number(c.split(" ")[0]), Number(d.split(" ")[0])], manager: []});
      } else {
        const sample = results.get(key);
        if (!sample) throw Error("Missing sample " + key);
        if (type === "phase") sample.manager.push(ms(b));
        if (type === "complete") sample.completion = ms(a);
      }
    }
  }
  return [...results.values()];
}
const aa = await samples([aaWorker, aaServer]);
const ab = await samples([abWorker, abServer]);
console.log("case\tarm\twarm_n\tfailures\tp50_ms\tp95_ms\tmanager_calls_min\tmanager_calls_max\tmanager_p50_ms\tmanager_p95_ms\trest_p50_ms\trest_p95_ms\tcomplete_p50_ms\tcomplete_p95_ms\tload_1min_min\tload_1min_max");
for (const name of new Set(ab.map((sample) => sample.name))) {
  const control = aa.filter((sample) => sample.name === name && sample.pair > 0 && sample.code === 0);
  const paired = ab.filter((sample) => sample.name === name && sample.pair > 0 && sample.code === 0);
  const deltas = (rows: Sample[]) => rows.filter((sample) => sample.arm === "base").map((left) => {
    const right = rows.find((sample) => sample.pair === left.pair && sample.arm === "candidate");
    if (!right) throw Error("Incomplete successful pair " + name + ":" + left.pair);
    return right.elapsed - left.elapsed;
  });
  for (const arm of ["base", "candidate"]) {
    const selected = ab.filter((sample) => sample.name === name && sample.arm === arm && sample.pair > 0);
    const pass = selected.filter((sample) => sample.code === 0);
    const counts = pass.map((sample) => sample.manager.length);
    const load = selected.flatMap((sample) => sample.load);
    console.log([name, arm, selected.length, selected.length - pass.length,
      ...metric(pass.map((sample) => sample.elapsed)), Math.min(...counts), Math.max(...counts),
      ...metric(pass.map((sample) => sum(sample.manager))),
      ...metric(pass.map((sample) => sample.elapsed - sum(sample.manager))),
      ...metric(pass.flatMap((sample) => sample.completion ?? [])),
      two(Math.min(...load)), two(Math.max(...load))].join("\t"));
  }
  const drift = deltas(control);
  const change = deltas(paired);
  console.error([name, drift.length, two(Math.min(...drift)), two(Math.max(...drift)),
    change.length, two(median(change)), two(Math.min(...change)), two(Math.max(...change))].join("\t"));
}
