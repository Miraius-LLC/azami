const cases = new Map<string, {index: number; exit: number; ms: number}[]>();
for (const path of Bun.argv.slice(2)) {
  for (const row of (await Bun.file(path).text()).trim().split("\n")) {
    const [name, index, exit, ns] = row.split("\t");
    if (!name || !/^\d+$/.test(index)) continue;
    const values = cases.get(name) ?? [];
    if (values.some((sample) => sample.index === Number(index))) throw new Error("Duplicate sample " + row);
    values.push({index: Number(index), exit: Number(exit), ms: Number(ns) / 1_000_000});
    cases.set(name, values);
  }
}
const fixed = (value: number | undefined) => value === undefined ? "—" : value.toFixed(2);
const median = (values: number[]) => values.length
  ? (values[Math.floor((values.length - 1) / 2)] + values[Math.floor(values.length / 2)]) / 2
  : undefined;
console.log("case\tfirst_ms\twarm_attempts\twarm_failures\tp50_ms\tp95_ms\tmin_ms\tmax_ms");
for (const [name, samples] of cases) {
  const warm = samples.filter((sample) => sample.index > 0);
  const values = warm.filter((sample) => sample.exit === 0).map((sample) => sample.ms).sort((a, b) => a - b);
  console.log([name, fixed(samples.find((sample) => sample.index === 0)?.ms), warm.length,
    warm.length - values.length, fixed(median(values)),
    fixed(values[Math.ceil(0.95 * values.length) - 1]), fixed(values[0]), fixed(values.at(-1))].join("\t"));
}
