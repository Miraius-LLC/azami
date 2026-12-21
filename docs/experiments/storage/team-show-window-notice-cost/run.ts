// Run with Bun in a shared-check slot against a disposable PostgreSQL installation.
import { createHash, randomBytes } from "node:crypto";
import { appendFileSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { join, resolve } from "node:path";

const [pgBin, a, b, output] = process.argv.slice(2, 6).map((path) => resolve(path));
if (!pgBin || !a || !b || !output) {
  throw new Error("Usage: bun run.ts PG_BIN AZAMI_A AZAMI_B NEW_OUTPUT_DIRECTORY");
}
mkdirSync(output);
const env = Object.fromEntries(Object.entries(process.env).filter(([key]) =>
  !/^(AZAMI_|PG|CLAUDE_|CODEX_|HERDR_)/.test(key),
));
Object.assign(env, {
  HOME: output, XDG_CONFIG_HOME: output, XDG_DATA_HOME: output,
  XDG_STATE_HOME: output, TOKIO_WORKER_THREADS: "2",
});
const digest = (value: string | Uint8Array) => createHash("sha256").update(value).digest("hex");
const token = randomBytes(32).toString("hex");
const result = (argv: string[], extraEnv = {}, stdin?: string) => Bun.spawnSync(argv, {
  cwd: output,
  env: { ...env, ...extraEnv },
  stdin: stdin === undefined ? "ignore" : Buffer.from(stdin),
});
function checked(argv: string[], extraEnv = {}, stdin?: string) {
  const completed = result(argv, extraEnv, stdin);
  if (completed.exitCode !== 0) {
    appendFileSync(join(output, "failure.log"), completed.stdout);
    appendFileSync(join(output, "failure.log"), completed.stderr);
    throw new Error(`${argv[0]} ${argv[1]} failed with exit ${completed.exitCode}`);
  }
  return completed.stdout.toString().trim();
}
async function port(): Promise<number> {
  const server = createServer();
  await new Promise<void>((ready) => server.listen(0, "127.0.0.1", ready));
  const address = server.address();
  if (!address || typeof address === "string") throw new Error("No fixture TCP port");
  await new Promise<void>((closed) => server.close(() => closed()));
  return address.port;
}

const pgPort = await port();
const pgData = join(output, "pg");
const pgLog = join(output, "postgres.log");
const pgSocket = join(output, "socket");
mkdirSync(pgSocket);
const pg = (tool: string, ...args: string[]) => checked([join(pgBin, tool), ...args]);
const sql = (database: string, input: string) => checked([
  join(pgBin, "psql"), "-X", "-qAt", "-v", "ON_ERROR_STOP=1",
  "-h", "127.0.0.1", "-U", "postgres", "-p", String(pgPort), "-d", database,
], {}, input);
const servers: ReturnType<typeof Bun.spawn>[] = [];
async function makeConfig(database: string) {
  const api = await port();
  let health = await port();
  while (health === api) health = await port();
  const config = join(output, `${database}.toml`);
  writeFileSync(config, `listen = "127.0.0.1:${api}"\nhealth_port = ${health}\n` +
    `database_url = "postgresql://postgres@127.0.0.1:${pgPort}/${database}?sslmode=disable"\n` +
    `client_token_sha256 = "${digest(token)}"\n`, { mode: 0o600 });
  return { api, health, config };
}
async function migrate(binary: string, name: string) {
  const { config } = await makeConfig(name);
  checked([binary, "server", "migrate", "--config", config]);
}
async function server(binary: string, label: string, database: string) {
  const { api, health, config } = await makeConfig(database);
  const log = Bun.file(join(output, `${label}.log`));
  const child = Bun.spawn([binary, "server", "start", "--config", config], {
    cwd: output, env, stdin: "ignore", stdout: log, stderr: log,
  });
  servers.push(child);
  const deadline = performance.now() + 30_000;
  while (performance.now() < deadline && child.exitCode === null) {
    try {
      const reply = await fetch(`http://127.0.0.1:${health}/readyz`, { signal: AbortSignal.timeout(500) });
      await reply.text();
      if (reply.ok) return { binary, api };
    } catch { /* Readiness permits connection refusal while the fixture starts. */ }
    await Bun.sleep(25);
  }
  throw new Error(`${label} failed before readiness`);
}
type Arm = Awaited<ReturnType<typeof server>>;
const expected = new Map<string, string>();
function normalize(value: unknown, origin: string): unknown {
  if (Array.isArray(value)) return value.map((item) => normalize(item, origin));
  if (!value || typeof value !== "object") return value;
  return Object.fromEntries(Object.entries(value).sort(([left], [right]) => left.localeCompare(right))
    .filter(([key, item]) => key !== "window_loss_notices" || !Array.isArray(item) || item.length !== 0)
        .map(([key, item]) => {
      if (key === "next_commands" && Array.isArray(item)) {
        return [key, item.map((command) =>
          typeof command === "string"
            ? command.replace(`AZAMI_SERVER_URL='${origin}/'`, "AZAMI_SERVER_URL='<fixture-origin>/'")
            : command)];
      }
      return [key, normalize(item, origin)];
    }));
}
function show(arm: Arm, team: string) {
  const origin = `http://127.0.0.1:${arm.api}`;
  const start = performance.now();
  const response = checked([arm.binary, "--json", "team", "show", "--operator", `--team=${team}`], {
    AZAMI_SERVER_URL: origin, AZAMI_TOKEN: token,
  });
  const elapsed = performance.now() - start;
  const body = JSON.parse(response);
  if (!response.includes(team)) throw new Error("Unexpected Team in CLI response");
  const normalized = JSON.stringify(normalize(body, origin));
  const hash = digest(normalized);
  const previous = expected.get(team);
  if (previous === undefined) {
    expected.set(team, hash);
    writeFileSync(join(output, `${team.slice(4)}-normalized.json`), normalized + "\n");
  } else if (previous !== hash) {
    writeFileSync(join(output, "different-response.json"), response + "\n");
    throw new Error(`Different CLI result for ${team}`);
  }
  return { elapsed, hash };
}
function condition(label: string) {
  const load = readFileSync("/proc/loadavg", "utf8").trim().split(/\s+/).slice(0, 3);
  appendFileSync(join(output, "conditions.tsv"), [label, new Date().toISOString(), ...load].join("\t") + "\n");
}

let started = false;
try {
  condition("setup");
  writeFileSync(join(output, "versions.txt"), [
    checked(["uname", "-smr"]), checked(["taskset", "-pc", String(process.pid)]),
    readFileSync("/proc/cpuinfo", "utf8").match(/^model name\s*:\s*(.+)$/m)?.[1] ?? "unknown CPU",
    pg("postgres", "--version"), Bun.version, `A ${digest(readFileSync(a))}`, `B ${digest(readFileSync(b))}`,
    `seed ${digest(readFileSync(join(import.meta.dir, "seed.sql")))}`,
  ].join("\n") + "\n");
  pg("initdb", "-D", pgData, "-U", "postgres", "-A", "trust", "--no-locale", "-E", "UTF8");
  pg("pg_ctl", "-D", pgData, "-l", pgLog, "-w", "-o",
    `-p ${pgPort} -h 127.0.0.1 -k ${pgSocket} -c log_line_prefix='%d|%p| '`, "start");
  started = true;
  sql("postgres", "CREATE DATABASE seed;");
  await migrate(a, "seed");
  sql("seed", readFileSync(join(import.meta.dir, "seed.sql"), "utf8"));
  const dimensions = sql("seed", `
    SELECT count(*), count(DISTINCT run_id),
      (SELECT max(size) FROM (SELECT count(*) size FROM azami_ledger_events GROUP BY run_id) teams),
      (SELECT count(*) FROM azami_messages),
      (SELECT count(*) FROM azami_direct_deliveries) FROM azami_ledger_events;`);
  writeFileSync(join(output, "fixture-counts.tsv"), `events|teams|max_events|messages|deliveries\n${dimensions}\n`);
  if (dimensions !== "93000|29|45700|92942|92942") throw new Error("Fixture dimensions differ");
  for (const db of ["arm_a", "arm_a2", "arm_b", "trace_a", "trace_b"]) {
    sql("postgres", `CREATE DATABASE ${db} TEMPLATE seed;`);
  }
  for (const db of ["arm_b", "trace_b"]) await migrate(b, db);
  const left = await server(a, "left", "arm_a");
  const control = await server(a, "control", "arm_a2");
  const candidate = await server(b, "candidate", "arm_b");
  const teams = ["run:g11-0", "run:g11-1"];
  if (process.argv[6] === "--setup-only") {
    for (const team of teams) {
      show(left, team);
      show(candidate, team);
    }
  } else {
    const samples = join(output, "samples.tsv");
    writeFileSync(samples, "cohort\tteam\tpair\torder\tarm\tms\tsha256\n");
    for (const [cohort, right, rightLabel] of [["AA", control, "A2"], ["AB", candidate, "B"]] as const) {
      for (const team of teams) {
        condition(`${cohort}:${team}:begin`);
        for (let warm = 0; warm < 5; warm++) {
          show(left, team);
          show(right, team);
        }
        for (let pair = 1; pair <= 40; pair++) {
          const arms = [[left, "A"], [right, rightLabel]] as const;
          const order = pair % 2 === 0 ? [...arms].reverse() : arms;
          for (const [arm, label] of order) {
            const { elapsed, hash } = show(arm, team);
            appendFileSync(samples, [cohort, team, pair, order[0][1], label, elapsed.toFixed(6), hash].join("\t") + "\n");
          }
        }
        condition(`${cohort}:${team}:end`);
      }
    }

    const traceFile = join(output, "trace-counts.tsv");
    writeFileSync(traceFile, "arm\tteam\tsample\texecuted\tnotice_queries\tnotice_ms\n");
    for (const [label, binary, database] of [["A", a, "trace_a"], ["B", b, "trace_b"]] as const) {
      sql("postgres", `ALTER DATABASE ${database} SET log_min_duration_statement = 0;`);
      const traced = await server(binary, `trace-${label}`, database);
      for (const team of teams) {
        show(traced, team);
        let text = "";
        for (let sample = 1; sample <= 20; sample++) {
          const offset = readFileSync(pgLog).length;
          show(traced, team);
          text = readFileSync(pgLog).subarray(offset).toString();
          const executed = text.split("\n").filter((line) =>
            line.startsWith(`${database}|`) && /duration: [\d.]+ ms\s+(execute |statement:)/.test(line));
          const notices = executed.filter((line) => line.includes("WITH notices AS"));
          appendFileSync(traceFile, [label, team, sample, executed.length, notices.length, notices[0]?.match(/duration: ([\d.]+)/)?.[1] ?? ""].join("\t") + "\n");
          if (executed.length < 2 || notices.length !== (label === "A" ? 0 : 1)) {
            throw new Error(`Missing or repeated statements in ${label} trace`);
          }
        }
        if (label === "B") {
          const statement = text.match(/WITH notices AS \([\s\S]*?ORDER BY observed DESC, id LIMIT 50/)?.[0];
          if (!statement) throw new Error("Missing captured notice SQL");
          const plan = sql(database, `PREPARE notice(text,boolean,bigint,bigint) AS ${statement};
            EXPLAIN (ANALYZE, BUFFERS, COSTS OFF) EXECUTE notice('${team}', false, 0, 0);`);
          writeFileSync(join(output, `${team.slice(4)}-notice-plan.txt`), plan + "\n");
        }
      }
    }
  }
  condition("complete");
} finally {
  for (const child of servers) {
    if (child.exitCode === null) child.kill("SIGTERM");
    await child.exited;
  }
  if (started) pg("pg_ctl", "-D", pgData, "-m", "fast", "-w", "stop");
  condition("stopped");
}
