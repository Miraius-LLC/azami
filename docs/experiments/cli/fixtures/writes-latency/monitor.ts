import { appendFileSync } from "node:fs";
import { loadavg } from "node:os";
const [log, ...args] = Bun.argv.slice(2);
function sample() {
  const before = Date.now();
  const processes = Bun.spawnSync(["/bin/ps", "-axo", "comm="]).stdout.toString().trim().split("\n");
  const busy = processes.filter((name) => /(?:^|[/ (])(?:cargo|cargo-nextest|rustc|nextest|sccache)\)?$/.test(name.trim())).length;
  const after = Date.now();
  appendFileSync(log, [before, after, busy, ...loadavg().map((value) => value.toFixed(2))].join("\t") + "\n");
}
sample();
const child = Bun.spawn(args, {stdin: "inherit", stdout: "inherit", stderr: "inherit"});
const ticker = setInterval(sample, 100);
try {
  process.exitCode = await child.exited;
} finally {
  clearInterval(ticker);
  sample();
}
