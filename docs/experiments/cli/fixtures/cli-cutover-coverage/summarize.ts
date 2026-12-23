type Slot = { first?: number; warm: number[]; exits: Map<number, number> };

const cases = new Map<string, Slot>();
for (const path of Bun.argv.slice(2)) {
  const rows = (await Bun.file(path).text()).trimEnd().split("\n").slice(1);
  for (const row of rows) {
    const [name, indexText, exitText, nsText] = row.split("\t");
    if (!name || !/^\d+$/.test(indexText) || !/^-?\d+$/.test(exitText) || !/^\d+$/.test(nsText)) {
      throw new Error("Invalid timing row in " + path);
    }
    const index = Number(indexText), exit = Number(exitText), ms = Number(nsText) / 1e6;
    const slot = cases.get(name) ?? { warm: [], exits: new Map() };
    cases.set(name, slot);
    slot.exits.set(exit, (slot.exits.get(exit) ?? 0) + 1);
    if (exit === 0) {
      if (index === 0) slot.first = ms;
      else slot.warm.push(ms);
    }
  }
}
console.log("case\tfirst_success_ms\twarm_success\tp50_ms\tp95_ms\tmin_ms\tmax_ms\tall_exit_counts");
const ms = (value?: number) => value?.toFixed(3) ?? "";
for (const [name, { first, warm, exits }] of cases) {
  warm.sort((left, right) => left - right);
  const n = warm.length;
  const p50 = n ? (warm[Math.floor((n - 1) / 2)] + warm[Math.floor(n / 2)]) / 2 : undefined;
  const p95 = n ? warm[Math.ceil(n * 0.95) - 1] : undefined;
  console.log([name, ms(first), n, ms(p50), ms(p95), ms(warm[0]), ms(warm.at(-1)),
    [...exits].sort(([left], [right]) => left - right).map(([exit, count]) => `${exit}=${count}`).join(","),
  ].join("\t"));
}
