import { readFileSync, existsSync } from "node:fs";
import { join } from "node:path";

const [directory, mode] = Bun.argv.slice(2);
const revision = "8c113febfe2abf9a5fa2c9a7b9ade424992444ea";
function read(name: string): Record<string, any>[] {
  const path = join(directory, name);
  return existsSync(path) ? readFileSync(path, "utf8").split("\n").filter(Boolean).map(JSON.parse) : [];
}
function ms(distribution: number[]) {
  if (!distribution.length) return ["", ""];
  const sorted = distribution.toSorted((a, b) => a - b);
  const median = (sorted[Math.floor((sorted.length - 1) / 2)]! + sorted[Math.floor(sorted.length / 2)]!) / 2;
  return [median.toFixed(3), sorted[Math.ceil(0.95 * sorted.length) - 1]!.toFixed(3)];
}
function log(fields: unknown[]) {
  console.log(fields.join("\t"));
}
const inventory = read("inventory-final.jsonl");
const plans = read("plans-quiet.jsonl");
const server = read("server-quiet.jsonl");
const fresh = read("fresh-worker-quiet.jsonl");
const worker = read("worker-quiet.jsonl");
const idle = read("idle-quiet.jsonl").find((row) => row.stage === "idle" && row.exit === 0);
const planById = Map.groupBy(plans, (row) => row.id);
if (mode === "inventory") {
  log(["source", "line", "shape_id", "class", "qualification", "sql"]);
  for (const entry of inventory) {
    const metrics = planById.get(entry.id) ?? [];
    const valid = metrics.some((row) => row.step > 0 && row.exit === 0);
    const state = entry.reason ?? (valid ? "measured" : metrics.length ? "fixture refused" : "not directly timed");
    log([entry.source, entry.line, entry.id, entry.kind, state, entry.sql ?? "—"]);
  }
} else {
  log(["stage", "plan", "p50_ms", "p95_ms", "passed", "attempted", "exit", "revision", "detail"]);
  type Exit = { exit: number };
  const row = (name: string, variant: string, samples: Exit[], metric: (row: any) => number | null, details: string) => {
    const passed = samples.filter((item) => item.exit === 0).map(metric).filter((value): value is number => Number.isFinite(value));
    const codes = [...new Set(samples.map((item) => item.exit))].sort().join(",");
    log([name, variant, ...ms(passed), passed.length, samples.length, codes || "not_run", revision, details]);
  };
  const lifecycle = (samples: Record<string, any>[], name: string, column: string, label: string) =>
    row(name, "-", samples.filter((item) => item.step > 0 || item.exit !== 0) as Exit[], (item) => item[column], label);
  lifecycle(server, "Server spawn to Ready", "ready_ms", "HTTP Ready; includes database open and reader registration");
  lifecycle(server, "Server Ready HTTP round trip", "ready_rpc_ms", "Successful last readiness request");
  lifecycle(server, "Server SIGTERM to exit", "stop_ms", "Includes listener drain and reader expiry update");
  for (const [samples, label] of [[fresh, "first cut"], [worker, "consecutive cuts"]] as const) {
    lifecycle(samples, "Worker reconnect " + label, "total_ms", "Loopback socket termination to Worker recovered");
    lifecycle(samples, "Worker disconnect detection " + label, "detection_ms", "Loopback socket termination to loss event");
    lifecycle(samples, "Worker recovery RPC " + label, "reconnect_rpc_ms", "Last observed attempt log to Server subscription log; includes handshake and SQL");
    const delays = samples.filter((item) => item.step > 0 || item.exit !== 0).map((item) =>
      ({ exit: item.exit, delay: item.attempts?.at(-1) ?? null }));
    row("Worker scheduled backoff " + label, "-", delays, (item) => item.delay, "Backoff measured by the Worker attempt event");
  }
  if (idle) {
    log(["Server and Worker periodic activity", "-", "", "", 1, 1, 0, revision,
      "Sustained idle window; see CPU/RSS/WAL evidence, no lifecycle latency distribution"]);
  }
  const sites = new Map(inventory.map((entry) => [entry.id, entry]));
  for (const [id, samples] of planById) {
    const site = sites.get(id);
    const name = `${site?.source}:${site?.line} ${id}`;
    for (const [planMode, group] of Map.groupBy(samples, (item) => item.mode)) {
      const timed = group.filter((item) => item.step > 0 || item.exit !== 0) as Exit[];
      const successful = group.filter((item) => item.exit === 0 && item.step > 0);
      const end = successful.at(-1);
      const natural = planMode === "auto" && end
        ? `; last auto plans custom=${end.custom} generic=${end.generic}; first five p50=${ms(group.filter((item) => item.exit === 0 && item.step < 5).map((item) => item.exec_ms + item.plan_ms))[0]}; executions 6 onward p50=${ms(group.filter((item) => item.exit === 0 && item.step >= 5).map((item) => item.exec_ms + item.plan_ms))[0]}`
        : "";
      const failure = group.filter((item) => item.exit !== 0).map((item) => item.code).join(",");
      const rows = successful.length ? [Math.min(...successful.map((item) => item.rows)), Math.max(...successful.map((item) => item.rows))].join("..") : "";
      row(name, planMode, timed, (item) => item.exec_ms + item.plan_ms,
        `EXPLAIN planning+execution; rows=${rows}${natural}${failure ? "; SQLSTATE=" + failure : ""}`);
    }
  }
}
