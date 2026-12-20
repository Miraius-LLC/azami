import { appendFileSync, readFileSync } from "node:fs";
import { createConnection, createServer, type Socket } from "node:net";
import { availableParallelism, loadavg } from "node:os";
import { once } from "node:events";

const [mode, scratch, rawPort, marker, psql, binary, journal] = Bun.argv.slice(2);
const port = Number(rawPort);
const smoke = mode === "--smoke";
const ca = `${scratch}/ca.crt`;
const password = readFileSync(`${scratch}/password`, "utf8").trim();
const test = "worker_connection::postgres_command_latency::measure_postgres_command_latency";
const childEnv = { PATH: "/usr/bin:/bin:/usr/sbin:/sbin", HOME: `${scratch}/home`, LC_ALL: "C" };
const record = (event: unknown) => appendFileSync(journal, `${JSON.stringify(event)}\n`);
const median = (values: number[]) => {
  const sorted = [...values].sort((a, b) => a - b);
  const halfway = Math.floor(sorted.length / 2);
  return sorted.length % 2 ? sorted[halfway] : (sorted[halfway - 1] + sorted[halfway]) / 2;
};
function requireCondition(condition: unknown, reason: string): asserts condition {
  if (!condition) throw new Error(reason);
}

type Connection = { accepted: number; connected?: number };
async function relay() {
  const sockets = new Set<Socket>();
  let delayMs = 0;
  const connections: Connection[] = [];
  const timers = new Set<ReturnType<typeof setTimeout>>();
  const server = createServer((client) => {
    const stamp: Connection = { accepted: Date.now() };
    connections.push(stamp);
    const upstream = createConnection({ host: "127.0.0.1", port });
    upstream.on("connect", () => { stamp.connected = Date.now(); });
    for (const [from, to] of [[client, upstream], [upstream, client]]) {
      sockets.add(from);
      from.setNoDelay(true);
      const delay = (action: () => void) => {
        const timer = setTimeout(() => {
          timers.delete(timer);
          if (!to.destroyed) action();
        }, delayMs);
        timers.add(timer);
      };
      // Bound outstanding data in each direction to one chunk. Resume on drain.
      from.on("data", (bytes) => {
        from.pause();
        delay(() => {
          if (to.write(bytes)) from.resume();
          else to.once("drain", () => from.resume());
        });
      });
      from.on("end", () => delay(() => to.end()));
      from.on("close", () => sockets.delete(from));
      from.on("error", () => to.destroy());
    }
  });
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  const address = server.address();
  if (typeof address !== "object" || !address) throw new Error("no relay address");
  return {
    port: address.port,
    connections,
    startDelay() { delayMs = 20; },
    close() {
      for (const timer of timers) clearTimeout(timer);
      for (const socket of sockets) socket.destroy();
      server.close();
    },
  };
}

async function admin(database: string, statement: string) {
  const result = Bun.spawnSync(
    [psql, "-XAt", "--no-password", "-v", "ON_ERROR_STOP=1", "-c", statement],
    {
      env: {
        ...childEnv, PGHOST: scratch, PGPORT: String(port), PGUSER: "azami_fixture",
        PGDATABASE: database, PGCONNECT_TIMEOUT: "3",
      },
    },
  );
  requireCondition(result.exitCode === 0, "disposable PostgreSQL administration failed");
  return result.stdout.toString().trim();
}

type Arm = { minimum: number; idleMs: number; idleSeconds: number; trace: boolean };
type Sample = {
  initial: unknown;
  idle_start_ms: number;
  start_ms: number;
  end_ms: number;
  elapsed_ms: number;
  sql_exchanges: number | null;
  entry_ms: number[];
  body_ms: number[];
  background_idle_statements: number;
  background_command_statements: number;
  connections: { kind: "ready" | "reuse"; unix_ms: number }[];
};
type Observed = Sample & {
  new_connections: number;
  idle_connections: number;
  reused: number;
  connection_setup_ms: number[];
  relay_tcp_ms: number[];
};

let serial = 0;
let slot = 0;
let slotEnd = 0;
let quietTimer: ReturnType<typeof setInterval> | undefined;
let highLoad = 0;
const active = new Set<() => void>();
const fast = 12_000;
const arm = (minimum: number, idleMs: number, trace = true, idleSeconds = 1): Arm =>
  ({ minimum, idleMs, trace, idleSeconds });
const now = () => performance.now();

function gateSlot(number: number, minutes: number) {
  if (quietTimer) clearInterval(quietTimer);
  slot = number;
  slotEnd = now() + minutes * 60_000;
  highLoad = 0;
  if (!smoke) {
    const limit = availableParallelism() / 4;
    requireCondition(loadavg()[0] < limit, "one-minute load exceeds the preregistered entry limit");
    quietTimer = setInterval(() => {
      highLoad = loadavg()[0] >= limit ? highLoad + 1 : 0;
      record({ kind: "load", slot, load_one_minute: loadavg()[0], limit });
      if (highLoad >= 2) {
        for (const stop of active) stop();
      }
    }, 60_000);
    quietTimer.unref();
  }
  record({ kind: "slot_start", slot, minutes });
}

function stillRunning() {
  requireCondition(now() < slotEnd, "slot deadline exceeded");
  requireCondition(highLoad < 2, "load exceeded the preregistered stop limit twice");
}

async function openSample(settings: Arm, delayed: boolean, probe?: "reference" | "verify" | "reject") {
  stillRunning();
  const name = `latency_${++serial}`;
  await admin("postgres", `CREATE DATABASE ${name} TEMPLATE latency_template`);
  const proxy = delayed ? await relay() : undefined;
  const targetPort = proxy?.port ?? port;
  if (probe === "reference") proxy?.startDelay();
  const url = new URL(`postgresql://azami_fixture@127.0.0.1:${targetPort}/${name}`);
  url.password = password;
  url.searchParams.set("sslmode", "verify-full");
  url.searchParams.set("sslrootcert", ca);
  record({ kind: "attempt", slot, serial, settings, delayed, probe: probe ?? null });
  const fixture = Bun.spawn([binary, "--exact", test, "--ignored", "--nocapture"], {
    stdin: "pipe", stdout: "pipe", stderr: "pipe",
    env: {
      ...childEnv,
      AZAMI_LATENCY_URL: url.href,
      AZAMI_LATENCY_PORT: String(targetPort),
      AZAMI_LATENCY_DATABASE: name,
      AZAMI_LATENCY_MARKER: marker,
      AZAMI_LATENCY_CA: ca,
      AZAMI_LATENCY_IDLE_MS: String(settings.idleMs),
      AZAMI_LATENCY_IDLE_SECONDS: String(settings.idleSeconds),
      AZAMI_LATENCY_MIN: String(settings.minimum),
      AZAMI_LATENCY_TRACE: settings.trace ? "1" : "0",
      ...(probe ? { AZAMI_LATENCY_PROBE: probe } : {}),
    },
  });
  const stop = () => { fixture.kill(); };
  active.add(stop);
  let ready!: () => void;
  const readyPromise = new Promise<void>((resolve) => { ready = resolve; });
  let payload: any;
  const stopTimer = setTimeout(stop, Math.max(1, slotEnd - now()));
  const read = (async () => {
    const lines = fixture.stdout.pipeThrough(new TextDecoderStream()).getReader();
    let pending = "";
    while (true) {
      const next = await lines.read();
      if (next.done) break;
      pending += next.value;
      const complete = pending.split("\n");
      pending = complete.pop() ?? "";
      for (const line of complete) {
        const index = line.indexOf("LATENCY ");
        if (index < 0) continue;
        const event = JSON.parse(line.slice(index + 8));
        record({ ...event, slot, sample: name });
        if (event.kind === "idle_start") proxy?.startDelay();
        if (event.kind === "ready") ready();
        if (event.kind === "result" || event.kind === "probe") payload = event.data;
      }
    }
  })();
  const done = Promise.all([fixture.exited, read, new Response(fixture.stderr).text()])
    .then(([exit, , stderr]) => {
      if (exit !== 0 || !payload) {
        // Don't print unscreened Rust errors from an invalid DB target.
        record({ kind: "fixture_failed", slot, sample: name, exit, stderr_bytes: stderr.length });
        if (smoke) console.error(stderr.replaceAll(password, "[fixture password]")
          .replaceAll(marker, "[fixture marker]").replaceAll(scratch, "[fixture directory]"));
        throw new Error(`sample fixture failed (exit ${exit})`);
      }
      return payload;
    })
    .finally(() => {
      clearTimeout(stopTimer);
      active.delete(stop);
      proxy?.close();
    });
  done.catch(() => {});
  return {
    target: url.href,
    ready: () => Promise.race([readyPromise, done.then(() => { throw new Error("missing ready event"); })]),
    stop,
    async finish(): Promise<Observed> {
      stillRunning();
      fixture.stdin.write("go\n");
      fixture.stdin.end();
      const sample = await done as Sample;
      const inCommand = (stamp: number) => stamp >= sample.start_ms && stamp <= sample.end_ms;
      const newConnections = sample.connections.filter((event) => event.kind === "ready" && inCommand(event.unix_ms));
      const accepts = proxy?.connections.filter((connection) => inCommand(connection.accepted)) ?? [];
      const durations = accepts.length === newConnections.length
        ? accepts.map((accepted, index) => newConnections[index].unix_ms - accepted.accepted)
        : [];
      const observed: Observed = {
        ...sample,
        new_connections: newConnections.length,
        reused: sample.connections.filter((event) => event.kind === "reuse" && inCommand(event.unix_ms)).length,
        idle_connections: sample.connections.filter((event) => event.kind === "ready" &&
          event.unix_ms >= sample.idle_start_ms && event.unix_ms < sample.start_ms).length,
        connection_setup_ms: durations,
        relay_tcp_ms: accepts.flatMap(({accepted, connected}) => connected === undefined ? [] : [connected - accepted]),
      };
      record({ kind: "attribution", slot, sample: name, ...observed });
      return observed;
    },
    probe: async () => (await done).exchange_ms as number[],
    rejection: async () => (await done).wrong_marker_rejected === true,
  };
}

type Pair = [Observed, Observed];

async function pairs(label: string, count: number, a: Arm, b: Arm, overlappingIdle = false) {
  const completed: Pair[] = [];
  for (let index = 0; index < count; index++) {
    const order = index % 2 === 0 ? [a, b] : [b, a];
    record({ kind: "pair_start", slot, label, index, order: index % 2 === 0 ? "AB" : "BA" });
    const left = await openSample(order[0], true);
    const right = overlappingIdle ? await openSample(order[1], true) : undefined;
    if (right) await Promise.all([left.ready(), right.ready()]);
    else await left.ready();
    const first = await left.finish();
    const second = right ?? await openSample(order[1], true);
    await second.ready();
    const last = await second.finish();
    const pair: Pair = index % 2 === 0 ? [first, last] : [last, first];
    requireCondition(JSON.stringify(pair[0].initial) === JSON.stringify(pair[1].initial), "initial fixtures differ");
    requireCondition(pair.every((value) => Math.abs((value.end_ms - value.start_ms) - value.elapsed_ms) <= 20),
      "wall and monotonic clocks disagree");
    completed.push(pair);
  }
  return completed;
}

function delta([a, b]: Pair) { return a.elapsed_ms - b.elapsed_ms; }
function matchingBackground([a, b]: Pair) {
  return a.background_idle_statements === b.background_idle_statements
    && a.background_command_statements === b.background_command_statements
    && a.background_command_statements <= 6;
}
function coldWarm(pair: Pair) {
  const [cold, warm] = pair;
  return matchingBackground(pair) && cold.new_connections === 1 && warm.new_connections === 0
    && cold.reused >= 1 && warm.reused >= 1 && warm.idle_connections <= 2
    && cold.connection_setup_ms.length === 1 && cold.connection_setup_ms[0] > 0
    && cold.connection_setup_ms[0] <= cold.elapsed_ms
    && cold.relay_tcp_ms.every((duration) => duration >= 0);
}
function distribution(samples: number[]) {
  const values = samples.toSorted((a, b) => a - b);
  const percentile = (fraction: number) => values[Math.max(0, Math.ceil(values.length * fraction) - 1)];
  return { count: samples.length, p50: median(values), p95: percentile(0.95), p99: percentile(0.99) };
}
function summary(pairs: Pair[]) {
  return {
    left: distribution(pairs.map(([left]) => left.elapsed_ms)),
    right: distribution(pairs.map(([, right]) => right.elapsed_ms)),
    paired_improvement: distribution(pairs.map(delta)),
  };
}

async function verifyExistingBudgets() {
  // Exact SQLx verification of every URL the existing CI fixture will read.
  slotEnd = now() + 90_000;
  const env: Record<string, string> = { ...childEnv, AZAMI_TEST_POSTGRES_DISPOSABLE: "1" };
  for (const name of [
    "AZAMI_TEST_POSTGRES_ROUND_TRIPS_URL",
    "AZAMI_TEST_POSTGRES_ROUND_TRIPS_MANY_TEAMS_URL",
    "AZAMI_TEST_POSTGRES_ROUND_TRIPS_ACTIVE_TEAMS_URL",
  ]) {
    const verification = await openSample(arm(0, 0), false, "verify");
    await verification.probe();
    env[name] = verification.target;
  }
  const child = Bun.spawn(
    [binary, "--exact", "worker_connection::postgres_member_cli_round_trip_budget", "--ignored"],
    { env, stdin: "ignore", stdout: "ignore", stderr: "ignore" },
  );
  const timer = setTimeout(() => child.kill(), Math.max(1, slotEnd - now()));
  const exit = await child.exited;
  clearTimeout(timer);
  record({ kind: "existing_sql_budget", exit });
  requireCondition(exit === 0, "the existing PostgreSQL SQL budget test failed");
}

try {
  requireCondition(await admin("postgres", "SELECT current_setting('azami.latency_fixture')") === marker,
    "the private admin socket was not the generated cluster");
  await admin("postgres", "CREATE DATABASE latency_template TEMPLATE template0");
  record({ kind: "start", mode, binary_sha256: await new Bun.CryptoHasher("sha256").update(await Bun.file(binary).bytes()).digest("hex"),
    logical_cpus: availableParallelism(), one_minute_load: loadavg()[0], platform: process.platform, arch: process.arch });
  await verifyExistingBudgets();
  gateSlot(1, smoke ? 1 : 30);
  if (smoke) {
    requireCondition(await (await openSample(arm(0, 0), false, "reject")).rejection(),
      "the wrong cluster marker was not rejected");
  }
  const direct = await (await openSample(arm(0, 0), false, "reference")).probe();
  const delayed = await (await openSample(arm(0, 0), true, "reference")).probe();
  const added = median(delayed) - median(direct);
  record({ kind: "reference", slot, direct_ms: direct, delayed_ms: delayed, added_ms: added });
  if (smoke) {
    await pairs("smoke_warm", 1, arm(0, 0), arm(1, 0));
    record({ kind: "smoke_slot_1_passed" });
    gateSlot(2, 1);
    await pairs("smoke_overlapping", 1, arm(0, 50), arm(1, 50), true);
    record({ kind: "smoke_passed", formal_pairs: 0 });
  } else {
    requireCondition(added >= 35 && added <= 45, "reference delay outside 40 +/- 5 ms");
    const aa = await pairs("idle_aa", 6, arm(0, fast), arm(0, fast));
    const ab = await pairs("idle_ab", 24, arm(0, fast), arm(1, fast));
    const warmAA = await pairs("warm_aa", 6, arm(0, 0), arm(0, 0));
    const warmAB = await pairs("warm_ab", 6, arm(0, 0), arm(1, 0));
    const overhead = await pairs("trace_on_off", 6, arm(0, 0), arm(0, 0, false));
    const spread = Math.max(...aa.map((pair) => Math.abs(delta(pair))));
    const warmSpread = Math.max(...warmAA.map((pair) => Math.abs(delta(pair))));
    const gain = median(ab.map(delta));
    const setup = median(ab.map(([cold]) => cold.connection_setup_ms[0]));
    record({ kind: "slot_1_summary", gain, spread, warmSpread, setup, aa: summary(aa), ab: summary(ab),
      warm_aa: summary(warmAA), warm_ab: summary(warmAB), trace_on_off: summary(overhead) });
    requireCondition(
      aa.every((pair) => matchingBackground(pair) && pair.every((sample) => sample.new_connections === 1))
      && ab.every(coldWarm)
      && [...warmAA, ...warmAB].every((pair) => matchingBackground(pair) && pair.every((sample) => sample.new_connections === 0))
      && gain >= 10 && gain > spread && Math.abs(gain - setup) <= Math.max(10, spread)
      && median(warmAB.map(delta)) >= -warmSpread
      && Math.abs(median(overhead.map(delta))) <= Math.max(5, warmSpread),
      "slot 1 gate failed",
    );
    record({ kind: "slot_1_passed" });
    gateSlot(2, 50);
    const natural = await pairs("natural_ab", 2, arm(0, 1_250_000, true, 600), arm(1, 1_250_000, true, 600), true);
    record({ kind: "slot_2_summary", natural: summary(natural) });
    requireCondition(natural.every((pair) => coldWarm(pair) && delta(pair) > 0),
      "slot 2 gate failed: both natural pairs must match background and favor B");
    record({ kind: "gate_passed" });
  }
} catch (error) {
  record({ kind: "stopped", slot, reason: (error as Error).message });
  console.error((error as Error).message);
  process.exitCode = 1;
} finally {
  if (quietTimer) clearInterval(quietTimer);
  for (const stop of active) stop();
}
