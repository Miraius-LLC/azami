import {appendFileSync} from "node:fs";
import {loadavg} from "node:os";
const [mode, fixture, a, b, journal] = Bun.argv.slice(2);
const series = mode === "AA"
  ? ["warm-A", "1-AA-A", "1-AA-B", "2-AA-A", "2-AA-B", "3-AA-A", "3-AA-B"]
  : ["1-AB-A", "1-AB-B", "2-BA-B", "2-BA-A", "3-AB-A", "3-AB-B",
     "4-BA-B", "4-BA-A", "5-AB-A", "5-AB-B"];
const start = performance.now();
for (const sample of series) {
  if (performance.now() - start > 710_000) process.exit(124);
  const binary = mode === "AB" && sample.endsWith("-B") ? b : a;
  const load = loadavg().map(v => Math.round(v * 100) / 100);
  const p = Bun.spawn([process.execPath, fixture, binary], {stdout:"pipe", stderr:"pipe"});
  const [out, error, code] = await Promise.all([new Response(p.stdout).text(), new Response(p.stderr).text(), p.exited]);
  const results: Record<string,unknown> = {};
  for (const direction of ["outbound", "inbound"]) {
    const prefix = "burst " + direction + " ";
    const matched = out.split("\n").find(line => line.startsWith(prefix));
    if (matched) results[direction] = JSON.parse(matched.slice(prefix.length));
  }
  const row = {phase: mode, sample, load, code, ...results};
  appendFileSync(journal, JSON.stringify(row) + "\n");
  console.log(JSON.stringify(row));
  if (code !== 0 || Object.keys(results).length !== 2) {
    console.error(error.replace(/\/[^\s]+/g, "<fixture>").slice(0, 500));
    process.exit(code || 1);
  }
}
