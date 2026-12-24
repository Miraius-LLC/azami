import { SQL } from "bun";
import { createHash, randomBytes } from "node:crypto";
import { appendFileSync, mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const [mode, binary, sampleCount = "21"] = Bun.argv.slice(2);
const url = new URL(Bun.env.AZAMI_LATENCY_DATABASE ?? "invalid:");
if (url.hostname !== "127.0.0.1" || url.pathname !== "/latency_restored")
  throw new Error("A disposable loopback restoration is required.");
const build = Bun.spawnSync([binary, "--version"]).stdout.toString().trim();
if (!build.includes("commit 8c113febfe2abf9a5fa2c9a7b9ade424992444ea; source clean"))
  throw new Error("The experiment requires the pinned release build.");
const db = new SQL(url.toString(), { max: 1, prepare: false });
const q = (statement: string, values: unknown[] = []) => db.unsafe(statement, values);
const sandbox = mkdtempSync("/tmp/az-lat.");
mkdirSync(join(sandbox, "run"), { mode: 0o700 });
const env = {
  PATH: "/usr/bin:/bin:/usr/sbin:/sbin", HOME: sandbox,
  XDG_CONFIG_HOME: join(sandbox, "cfg"), XDG_DATA_HOME: join(sandbox, "data"),
  XDG_STATE_HOME: join(sandbox, "state"), XDG_RUNTIME_DIR: join(sandbox, "run"),
};
const hash = (str: string) => createHash("sha256").update(str).digest("hex");
const port = () => {
  const socket = Bun.listen({ hostname: "127.0.0.1", port: 0, socket: { data() {} } });
  const selected = socket.port;
  socket.stop(true);
  return selected;
};
const api = port();
let health = port();
if (health === api) health = port();
const config = join(sandbox, "server.toml");
writeFileSync(config, `listen = "127.0.0.1:${api}"\nhealth_port = ${health}\ndatabase_url = "${url}"\n`, { mode: 0o600 });
const startedProcesses = new Set<ReturnType<typeof spawn>>();
const events: { name: string; time: number; duration?: number; backoff?: number }[] = [];
function spawn(role: "server" | "worker", args: string[]) {
  const sink = () => {
    let buffered = "";
    const decoder = new TextDecoder();
    return (chunk: Uint8Array) => {
      buffered += decoder.decode(chunk, { stream: true });
      let newline = buffered.indexOf("\n");
      while (newline >= 0) {
        const line = buffered.slice(0, newline).trimEnd();
        buffered = buffered.slice(newline + 1);
        newline = buffered.indexOf("\n");
        appendFileSync(join(sandbox, role + ".log"), line + "\n", { mode: 0o600 });
        if (role === "worker" && line.includes("Worker connected and running.")) {
          events.push({ name: "fixture_worker_ready", time: performance.now() });
          continue;
        }
        try {
          const record = JSON.parse(line);
          const event = record.event ?? record.fields?.event ?? record.fields?.message;
          const observable = typeof event === "string" && (event.startsWith("worker_") ||
            ["Waiting for ledger migrations", "Registering the ledger reader", "Server listening",
              "server_reader_retired"].includes(event));
          if (observable)
            events.push({ name: event, time: performance.now(),
              duration: record.disconnected_ms, backoff: record.backoff_ms });
        } catch { /* Only typed events delimit measured Worker outages. */ }
      }
    };
  };
  const terminalSink = sink();
  const child = role === "worker"
    ? Bun.spawn([binary, "--lang", "en", ...args], { env, cwd: sandbox,
        terminal: { cols: 100, rows: 24, data: (_, bytes) => terminalSink(bytes) } })
    : Bun.spawn([binary, ...args], { env, cwd: sandbox, stdout: "pipe", stderr: "pipe" });
  const output = role === "worker" ? Promise.resolve([]) : Promise.all(
    [child.stdout, child.stderr].map(async (stream) => {
      const consume = sink();
      for await (const chunk of stream as ReadableStream<Uint8Array>) consume(chunk);
    }),
  );
  const process = { child, output };
  startedProcesses.add(process);
  return process;
}
async function stop(process: ReturnType<typeof spawn>, signal: "SIGTERM" | "SIGINT") {
  const start = performance.now();
  if (process.child.exitCode === null) process.child.kill(signal);
  let timer: ReturnType<typeof setTimeout> | undefined;
  const code = await Promise.race([process.child.exited, new Promise<null>((resolve) => {
    timer = setTimeout(() => resolve(null), 6_000);
  })]);
  clearTimeout(timer);
  if (code === null) {
    process.child.kill("SIGKILL");
    await process.child.exited;
  }
  await process.output;
  process.child.terminal?.close();
  startedProcesses.delete(process);
  return { ms: performance.now() - start, code: code ?? 124 };
}
async function until<T>(label: string, deadlineMs: number, condition: () => T | undefined | Promise<T | undefined>) {
  const deadline = performance.now() + deadlineMs;
  while (performance.now() < deadline) {
    const result = await condition();
    if (result !== undefined) return result;
    await Bun.sleep(5);
  }
  throw new Error(label + " reached the probe deadline.");
}
async function startServer() {
  const start = performance.now();
  const process = spawn("server", ["server", "start", "--config", config]);
  const readyChecks = await until("Server Ready", 6_000, async () => {
    if (process.child.exitCode !== null) throw new Error("Server exited before Ready.");
    try {
      const before = performance.now();
      const result = await fetch(`http://127.0.0.1:${health}/readyz`,
        { signal: AbortSignal.timeout(500), headers: { connection: "close" } });
      return result.ok ? performance.now() - before : undefined;
    } catch { return undefined; }
  });
  return { process, ms: performance.now() - start, readyChecks };
}
function processUsage(pid: number) {
  const result = Bun.spawnSync(["ps", "-p", String(pid), "-o", "time=,rss="]);
  const [time, rss] = result.stdout.toString().trim().split(/\s+/u);
  if (!time || !rss) return null;
  const parts = time.split(":").map(Number);
  const cpu = parts.reduce((seconds, segment) => seconds * 60 + segment, 0);
  return { cpu_ms: cpu * 1_000, rss_kib: Number(rss) };
}
const traffic = new Set<Bun.Socket<Relay>>();
const tcpEvents: number[] = [];
type Relay = { other?: Bun.Socket<Relay>; pending: Buffer[] };
const socketHandlers: Bun.SocketHandler<Relay> = {
  data(socket, data) {
    if (!socket.data.other) socket.data.pending.push(Buffer.from(data));
    else {
      // The tiny loopback fixture never sends bulk payloads to this Node.
      const count = socket.data.other.write(data);
      if (count !== data.length) socket.terminate();
    }
  },
  close(socket) {
    traffic.delete(socket);
    socket.data.other?.terminate();
  },
  error(socket) {
    traffic.delete(socket);
    socket.data.other?.terminate();
  },
};
const relay = Bun.listen<Relay>({ hostname: "127.0.0.1", port: 0, socket: {
  ...socketHandlers,
  open(front) {
    front.data = { pending: [] };
    traffic.add(front);
    void Bun.connect<Relay>({ hostname: "127.0.0.1", port: api, data: { other: front, pending: [] }, socket: {
      ...socketHandlers,
      open(back) {
        if (!traffic.has(front)) { back.terminate(); return; }
        traffic.add(back);
        tcpEvents.push(performance.now());
        front.data.other = back;
        for (const pending of front.data.pending) back.write(pending);
        front.data.pending.length = 0;
      },
    }}).catch(() => front.terminate());
  },
}});
const origin = `http://127.0.0.1:${relay.port}`;
const node = "node:" + randomBytes(16).toString("hex");
const token = randomBytes(32).toString("hex");
async function prepareWorker() {
  await q("INSERT INTO azami_worker_registrations (node_id,origin,worker_digest) VALUES ($1,$2,decode($3,'hex'))",
    [node, origin, hash(token)]);
  const credentials = join(env.XDG_DATA_HOME, "azami", "credentials");
  mkdirSync(credentials, { recursive: true, mode: 0o700 });
  const configDir = join(env.XDG_CONFIG_HOME, "azami");
  mkdirSync(configDir, { recursive: true, mode: 0o700 });
  writeFileSync(join(configDir, "config.toml"), `version = 1\nserver_url = "${origin}"\n`, { mode: 0o600 });
  writeFileSync(join(credentials, "worker-" + hash("worker:" + origin)), token, { mode: 0o600 });
  return spawn("worker", ["worker", "start"]);
}
async function wal() {
  const [sample] = await q("SELECT pg_current_wal_insert_lsn()::text AS lsn");
  return sample.lsn as string;
}
async function walSince(previous: string) {
  const [sample] = await q("SELECT pg_wal_lsn_diff(pg_current_wal_insert_lsn(),$1::pg_lsn)::text AS bytes", [previous]);
  return Number(sample.bytes);
}
async function stats() {
  return await q(`SELECT CASE
    WHEN query LIKE '%azami_ledger_readers%' AND query LIKE 'UPDATE%' THEN 'reader-renew-or-retire'
    WHEN query LIKE '%azami_report_content%' THEN 'report-content'
    WHEN query LIKE '%azami_message_bodies%' OR query LIKE '%body_swept%' THEN 'message-body'
    WHEN query LIKE '%azami_direct_deliveries%' THEN 'direct-delivery'
    WHEN query LIKE '%azami_worker_registrations%' THEN 'worker-registration'
    WHEN query LIKE 'SELECT changed.run_id,%' THEN 'known-reoffer-runs'
    WHEN query LIKE 'SELECT COALESCE(MAX(sequence)%' AND query LIKE '%azami_ledger_events%' THEN 'ledger-watermark'
    WHEN query LIKE '%azami_ledger_events%' THEN 'ledger-events'
    ELSE 'other' END AS bucket,
    sum(calls)::text AS calls, sum(rows)::text AS rows, sum(total_exec_time) AS exec_ms
    FROM pg_stat_statements WHERE dbid=(SELECT oid FROM pg_database WHERE datname=current_database())
    AND query NOT LIKE '%pg_stat_statements%' GROUP BY 1 ORDER BY 1`);
}
function pgCpu() {
  const container = Bun.env.AZAMI_PG_CONTAINER;
  if (!container) return null;
  const context = Bun.env.AZAMI_PG_DOCKER_CONTEXT;
  const result = Bun.spawnSync(["docker", ...(context ? ["--context", context] : []),
    "exec", container, "cat", "/sys/fs/cgroup/cpu.stat"]);
  const value = result.stdout.toString().match(/^usage_usec (\d+)$/mu)?.[1];
  return value ? Number(value) : null;
}
try {
  const [{ major }] = await q("SELECT current_setting('server_version_num')::int / 10000 AS major");
  if (major !== 19) throw new Error("Expected PostgreSQL 19.");
  const walBefore = await wal();
  if (mode === "server") {
    for (let step = 0; step < Number(sampleCount); step++) {
      const mark = performance.now();
      const { process, ms, readyChecks } = await startServer();
      const usage = processUsage(process.child.pid);
      const { ms: stop_ms, code: exit } = await stop(process, "SIGTERM");
      const phases = events.filter((event) => event.time >= mark)
        .map((event) => [event.name, event.time - mark]);
      console.log(JSON.stringify({ stage: "server", step, ready_ms: ms, ready_rpc_ms: readyChecks, stop_ms, exit, phases, usage }));
      if (exit !== 0) throw new Error("Server did not exit cleanly.");
    }
  } else if (mode === "worker" || mode === "fresh-worker" || mode === "idle") {
    const { process: server } = await startServer();
    let worker = await prepareWorker();
    let workerStart = performance.now();
    const subscribed = () => until("Server subscription", 5_000, () => {
      if (worker.child.exitCode !== null) throw new Error("Worker exited during fixture setup.");
      return traffic.size >= 2 && events.some((event) => event.name === "fixture_worker_ready" && event.time >= workerStart)
        ? true : undefined;
    });
    await subscribed();
    // Wait for the authenticated name to be looked up before triggering the
    // first untimed outage. The lookup is outside each measured outage.
    await until("Worker auth lookup", 5_000, async () => {
      const rows = await stats();
      return rows.some((row) => row.bucket === "worker-registration" && Number(row.calls) > 1) ? true : undefined;
    });
    if (mode === "worker" || mode === "fresh-worker") {
      const before = await stats();
      const workerWal = await wal();
      for (let step = 0; step < Number(sampleCount); step++) {
        const start = performance.now();
        for (const socket of [...traffic]) socket.terminate();
        const reconnect = await until("Worker reconnect", 5_000, () =>
          events.find((event) => event.name === "worker_reconnected" && event.time >= start));
        const loss = events.find((event) => event.name === "worker_connection_lost" && event.time >= start);
        const attempts = events.filter((event) => event.name === "worker_reconnect_attempt" &&
          event.time >= start && event.time <= reconnect.time);
        const subscription = events.find((event) => event.name === "worker_connected" &&
          event.time >= start && event.time <= reconnect.time);
        const tcp = tcpEvents.find((time) => time >= start);
        console.log(JSON.stringify({ stage: mode, step, exit: 0, total_ms: reconnect.time - start,
          reported_outage_ms: reconnect.duration, detection_ms: loss ? loss.time - start : null,
          reconnect_rpc_ms: subscription && attempts.at(-1) ? subscription.time - attempts.at(-1)!.time : null,
          accepted_after_tcp_ms: subscription && tcp !== undefined ? subscription.time - tcp : null,
          attempts: attempts.map((event) => event.backoff), usage: processUsage(worker.child.pid) }));
        if (mode === "fresh-worker" && step + 1 < Number(sampleCount)) {
          const stopped = await stop(worker, "SIGINT");
          if (stopped.code !== 0) throw new Error("Worker did not exit cleanly.");
          workerStart = performance.now();
          worker = spawn("worker", ["worker", "start"]);
          await subscribed();
        }
      }
      const entries = await stats();
      console.log(JSON.stringify({ stage: "worker-sql", mode, exit: 0, wal_bytes: await walSince(workerWal),
        pg: entries.map((entry) => {
          const prior = before.find((item) => item.bucket === entry.bucket);
          return { bucket: entry.bucket, calls: Number(entry.calls) - Number(prior?.calls ?? 0),
            exec_ms: Number(entry.exec_ms) - Number(prior?.exec_ms ?? 0) };
        }) }));
    } else {
      const before = await stats();
      const idleWal = await wal();
      const pgBefore = pgCpu();
      const usage = { server: processUsage(server.child.pid), worker: processUsage(worker.child.pid) };
      const captured = [];
      const start = performance.now();
      // Periodic resource observation is paired with the process CPU counters.
      for (let i = 0; i < 22; i++) {
        await Bun.sleep(3_000);
        captured.push({ server: processUsage(server.child.pid), worker: processUsage(worker.child.pid) });
      }
      const elapsed = performance.now() - start;
      const pgAfter = pgCpu();
      const after = await stats();
      const changes = after.map((row) => {
        const prior = before.find((candidate) => candidate.bucket === row.bucket);
        return { bucket: row.bucket, calls: Number(row.calls) - Number(prior?.calls ?? 0),
          rows: Number(row.rows) - Number(prior?.rows ?? 0), exec_ms: Number(row.exec_ms) - Number(prior?.exec_ms ?? 0) };
      });
      console.log(JSON.stringify({ stage: "idle", exit: 0, elapsed_ms: elapsed, usage_before: usage, usage: captured,
        pg_cpu_us: pgAfter === null || pgBefore === null ? null : pgAfter - pgBefore,
        pg: changes, wal_bytes: await walSince(idleWal) }));
    }
    const stopped = await stop(worker, "SIGINT");
    if (stopped.code !== 0) throw new Error("Worker did not exit cleanly.");
    const stoppedServer = await stop(server, "SIGTERM");
    if (stoppedServer.code !== 0) throw new Error("Server did not exit cleanly.");
  } else {
    throw new Error("Select server, worker, fresh-worker, or idle.");
  }
  console.log(JSON.stringify({ stage: "summary", mode, exit: 0, wal_bytes: await walSince(walBefore) }));
} catch (failure) {
  console.log(JSON.stringify({ stage: mode, exit: 1, reason: failure instanceof Error ? failure.message : "fixture_error" }));
  process.exitCode = 1;
  console.error("Private fixture logs are in " + sandbox);
} finally {
  relay.stop(true);
  for (const socket of traffic) socket.terminate();
  for (const process of startedProcesses) await stop(process, "SIGTERM");
  await db.close();
}
