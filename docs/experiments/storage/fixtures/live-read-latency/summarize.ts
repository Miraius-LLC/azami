import { readFileSync } from "node:fs";

const [path, title = "cohort"] = process.argv.slice(2);
if (!path) throw Error("Usage: bun summarize.ts NUMERIC_TRACE [LABEL]");
type Sample = {
  phase: string;
  op: string;
  arm: string;
  wall: number;
  connections: number[];
  rpc: number[];
  imposed: number[];
  sql: number[];
  commits: number;
  server: number[];
  herdr: number[];
  credentials: number[];
  lockWait: number[];
  methods: string[];
};

const records = new Map<string, Sample>();
const lookup = (id: string) => {
  const [phase, op] = id.split(":");
  const sample = records.get(id) ?? { phase, op, arm: "measured", wall: 0, connections: [], rpc: [], imposed: [], sql: [], commits: 0,
    server: [], herdr: [], credentials: [], lockWait: [], methods: [] };
  records.set(id, sample);
  return sample;
};
for (const line of readFileSync(path, "utf8").split("\n")) {
  const [kind, id, name, label, duration, extra] = line.trim().split(/ +/u);
  if (!id) continue;
  if (["PROFILE_CLIENT", "PROFILE_COMMAND", "PROFILE_SERVER", "PROFILE_SQL", "LOCK_COMMAND", "LOCK_SAMPLE"].includes(kind)) {
    const entry = lookup(id);
    switch (kind) {
      case "PROFILE_CLIENT":
        if (name === "PROFILE_CONNECTION" && extra === "true") entry.connections.push(Number(duration));
        if (name === "PROFILE_RPC") {
          entry.rpc.push(Number(duration));
          entry.imposed.push(Number(extra));
          entry.methods.push(label);
        }
        if (name === "PROFILE_LOCAL" && label === "herdr_observe") entry.herdr.push(Number(duration));
        if (name === "PROFILE_LOCAL" && label === "credential_store") entry.credentials.push(Number(duration));
        break;
      case "PROFILE_COMMAND":
        entry.arm = extra ?? "control";
        entry.wall = Number(label);
        break;
      case "LOCK_COMMAND":
        if (name !== "0" || duration !== "true") throw Error("Unverified lab command");
        entry.wall = Number(label);
        break;
      case "PROFILE_SERVER":
        entry.server.push(Number(label));
        break;
      case "PROFILE_SQL":
        entry.sql.push(Number(duration));
        if (label === "COMMIT") entry.commits++;
        break;
      case "LOCK_SAMPLE":
        entry.lockWait.push(Number(label));
        break;
    }
  }
}
const med = (values: number[]) => {
  const sorted = values.toSorted((a, b) => a - b);
  const mid = Math.floor(sorted.length / 2);
  return !sorted.length ? NaN : sorted.length % 2 ? sorted[mid] : (sorted[mid - 1] + sorted[mid]) / 2;
};
const sum = (values: number[]) => values.reduce((total, value) => total + value, 0);
const ms = (ns: number) => (ns / 1e6).toFixed(3);
const groups = new Map<string, Sample[]>();
for (const sample of records.values()) {
  if (!sample.wall || sample.phase === "warm") continue;
  const key = [sample.phase, sample.op, sample.arm].join(":");
  const group = groups.get(key) ?? [];
  group.push(sample);
  groups.set(key, group);
}
console.log("Cohort | command | n | wall m/p95 | Herdr n/ms | cred n/ms | conn n/ms | RPC n/ms | added | server n/ms | SQL n/ms/query ms | lock wait | RPC remainder* | local remainder | RPC methods");
for (const [key, group] of [...groups.entries()].toSorted()) {
  const p95 = group.map(row => row.wall).toSorted((a, b) => a - b)[Math.ceil(group.length * 0.95) - 1];
  const sampleMedian = (read: (row: Sample) => number) => med(group.map(read));
  const time = (read: (row: Sample) => number) => ms(sampleMedian(read));
  if (group[0].arm === "control") {
    console.log(`${title} | ${key} | ${group.length} | ${time(row => row.wall)}/${ms(p95)} | — | — | — | — | — | — | — | — | — | — | —`);
    continue;
  }
  const pair = (read: (row: Sample) => number[]) => `${sampleMedian(row => read(row).length)}/${time(row => sum(read(row)))}`;
  const counts = [...new Set(group.map(row => row.methods.join("+")))];
  const sql = sampleMedian(row => row.sql.length + row.commits);
  const sqlLabel = sql ? `${sql}/${time(row => sum(row.sql))}/${ms(med(group.flatMap(row => row.sql)))}` : "—";
  const lab = group[0].phase.startsWith("delay");
  const server = lab ? pair(row => row.server) : "—";
  const lockWait = lab ? time(row => sum(row.lockWait)) : "—";
  const breakdown = `${pair(row => row.herdr)} | ${pair(row => row.credentials)} | ${pair(row => row.connections)} | ${pair(row => row.rpc)} | ${time(row => sum(row.imposed))} | ${server} | ${sqlLabel} | ${lockWait} | ${time(row => sum(row.rpc) - sum(row.connections) - sum(row.server) - sum(row.imposed))} | ${time(row => row.wall - sum(row.herdr) - sum(row.credentials) - sum(row.rpc))} | ${counts.join(",")}`;
  console.log(`${title} | ${key} | ${group.length} | ${time(row => row.wall)}/${ms(p95)} | ${breakdown}`);
}
