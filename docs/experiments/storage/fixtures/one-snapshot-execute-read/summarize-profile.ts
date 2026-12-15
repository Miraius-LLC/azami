const source = await Bun.file(Bun.argv[2]).text();
const pairs = new Map<number, number[]>();
const kinds: { name: string; count: number; bytes: number }[] = [];
for (const line of source.trim().split("\n")) {
  const [kind, id, ...fields] = line.split(/\s+/u);
  if (kind === "HISTORY_PROFILE") {
    const sample = Number(id);
    if (fields[0] !== "11800" || pairs.has(sample)) throw Error("Unexpected history count or sample ID");
    pairs.set(sample, fields.slice(1).map((value) => Number(value) / 1e6));
  } else if (kind === "HISTORY_SQL") {
    const pair = pairs.get(Number(id));
    if (!pair) throw Error("Missing client observation");
    if (fields[0] === "Serialization:") pair[4] = Number(fields[1].split("=")[1]);
    if (fields[0] === "Execution") pair[5] = Number(fields[2]);
  } else if (kind === "HISTORY_KIND") {
    kinds.push({ name: id, count: Number(fields[0]), bytes: Number(fields[1]) });
  }
}
pairs.delete(0);
if (pairs.size !== 12 || [...pairs.values()].some((row) => row.length !== 6 || row.some((value) => !Number.isFinite(value)))) {
  throw Error("Expected 12 complete paired observations");
}
const series = [...pairs.values()].map(([fetch, typed, domain, replay, serialization, execution]) => [
  execution - serialization, serialization, fetch - execution, typed, domain, typed + domain, replay, fetch, fetch + typed + domain + replay,
]);
const labels = ["Database executor", "Binary serialization", "Transfer and driver residual", "Typed SQL rows", "Event decode and envelope validation",
  "Combined decode", "Formation replay", "Raw row fetch", "Staged total"];
console.log("Stage\tMedian ms\tMin ms\tMax ms");
for (const [index, label] of labels.entries()) {
  const values = series.map((row) => row[index]).toSorted((a, b) => a - b);
  console.log([label, (values[5] + values[6]) / 2, values[0], values[11]].map((item) => typeof item === "number" ? item.toFixed(3) : item).join("\t"));
}
const count = kinds.reduce((total, item) => total + item.count, 0);
const bytes = kinds.reduce((total, item) => total + item.bytes, 0);
if (count !== 11800) throw Error("Unexpected inventory total");
console.log("Event\tRows\tDataRow bytes");
for (const item of kinds.toSorted((a, b) => b.bytes - a.bytes)) console.log([item.name, item.count, item.bytes].join("\t"));
console.log(["Total", count, bytes].join("\t"));
