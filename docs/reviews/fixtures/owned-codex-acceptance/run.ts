import { Database } from "bun:sqlite";
import { randomBytes } from "node:crypto";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { isAbsolute, join, resolve } from "node:path";

const fixtureMarker = ".owned-codex-acceptance";
const repo = resolve(import.meta.dir, "../../../..");

function requireInput(value: string | undefined, description: string): string {
  if (!value) throw new Error(`Expected ${description}.`);
  return value;
}

function profile(root: string): Record<string, string> {
  const origin = readFileSync(join(root, "origin"), "utf8").trim();
  if (!/^https:\/\/localhost:[0-9]+$/.test(origin)) {
    throw new Error("Expected the fixture's HTTPS loopback origin.");
  }
  return {
    PATH: process.env.PATH ?? "/usr/bin:/bin",
    TERM: process.env.TERM ?? "xterm",
    HOME: join(root, "home"),
    XDG_CONFIG_HOME: join(root, "config"),
    XDG_DATA_HOME: join(root, "data"),
    XDG_STATE_HOME: join(root, "state"),
    XDG_RUNTIME_DIR: join(root, "runtime"),
    CODEX_HOME: join(root, "codex"),
    CLAUDE_CONFIG_DIR: join(root, "claude"),
    HERDR_SESSION: readFileSync(join(root, fixtureMarker), "utf8").trim(),
    AZAMI_SERVER_URL: origin,
  };
}

function fixture(root: string | undefined): string {
  const path = realpathSync(requireInput(root, "a fixture directory"));
  if (!/^azami-ac-[a-f0-9]{16}\n$/.test(readFileSync(join(path, fixtureMarker), "utf8"))) {
    throw new Error("Expected a directory created by init.");
  }
  return path;
}

function isolatedPort() {
  return Bun.listen({
    hostname: "127.0.0.1",
    port: 0,
    socket: { data() {} },
  });
}

function runOk(args: string[], cwd: string, env: Record<string, string | undefined>) {
  const child = Bun.spawnSync(args, { cwd, env, stdin: "ignore", stdout: "inherit", stderr: "inherit" });
  if (child.exitCode !== 0) throw new Error(`Command failed with exit ${child.exitCode}: ${args[0]}`);
}

function init(base: string): string {
  // Keep admin and Worker socket paths short enough for macOS sockaddr_un.
  const parent = realpathSync(base);
  if (Buffer.byteLength(parent) > 36) throw new Error("Choose a short temporary parent path, such as /var/tmp.");
  const root = mkdtempSync(join(parent, "azac-"));
  try {
    const api = isolatedPort();
    const health = isolatedPort();
    writeFileSync(join(root, "origin"), `https://localhost:${api.port}\n`);
    const settings = [
      `listen = "127.0.0.1:${api.port}"`,
      `health_port = ${health.port}`,
      'database_url = "sqlite://ledger.db?mode=rwc"',
      'tls_cert = "cert.pem"',
      'tls_key = "key.pem"',
      'tls_ca = "ca.pem"',
      "[enrollment_admin]",
      `runtime_directory = ${JSON.stringify(join(root, "admin"))}`,
      `https_origin = "https://localhost:${api.port}"`,
      `bootstrap_sha256 = "${randomBytes(32).toString("hex")}"`,
    ];
    api.stop(true);
    health.stop(true);
    writeFileSync(join(root, fixtureMarker), `azami-ac-${randomBytes(8).toString("hex")}\n`);
    for (const dir of ["home", "config", "data", "state", "runtime", "codex", "claude", "admin"]) {
      mkdirSync(join(root, dir), { mode: 0o700 });
    }
    const env = profile(root);
    runOk(["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "2",
      "-subj", "/CN=Azami acceptance CA", "-addext", "basicConstraints=critical,CA:TRUE",
      "-addext", "keyUsage=critical,keyCertSign", "-keyout", "ca-key.pem", "-out", "ca.pem"], root, env);
    runOk(["openssl", "req", "-new", "-newkey", "rsa:2048", "-nodes", "-subj", "/CN=localhost",
      "-keyout", "key.pem", "-out", "localhost.csr"], root, env);
    writeFileSync(join(root, "localhost.ext"),
      "subjectAltName=DNS:localhost\nbasicConstraints=critical,CA:FALSE\nextendedKeyUsage=serverAuth\n");
    runOk(["openssl", "x509", "-req", "-in", "localhost.csr", "-CA", "ca.pem", "-CAkey",
      "ca-key.pem", "-CAcreateserial", "-days", "2", "-extfile", "localhost.ext", "-out", "cert.pem"], root, env);
    writeFileSync(join(root, "server.toml"), `${settings.join("\n")}\n`);
    writeFileSync(join(root, "formation.toml"), 'version = 1\nid = "owned-acceptance"\ncoordinator = "lead"\n\n[[roles]]\nid = "lead"\n\n[[roles]]\nid = "receiver"\n');
    return root;
  } catch (error) {
    rmSync(root, { recursive: true });
    throw error;
  }
}

function ledger(root: string, team: string) {
  using db = new Database(join(root, "ledger.db"), { readonly: true });
  const events = db.query(`
    SELECT sequence, event_id, assignment_id, event_type, schema_version, command_id, causation_id
    FROM azami_ledger_events WHERE run_id = ? ORDER BY sequence
  `).all(team);
  if (events.length === 0) throw new Error("No events for that Team ID.");
  const commandRanges = db.query(`
    SELECT command_id, first_sequence, last_sequence
    FROM azami_ledger_command_results WHERE run_id = ? ORDER BY first_sequence
  `).all(team);
  return { team, events, commandRanges };
}

async function checkServer(root: string, binary: string) {
  const env = profile(root);
  const log = Bun.file(join(root, "server.log"));
  const server = Bun.spawn([binary, "server", "start", "--config", "server.toml"], {
    cwd: root, env, stdin: "ignore", stdout: log, stderr: log,
  });
  try {
    const deadline = performance.now() + 15_000;
    while (performance.now() < deadline && server.exitCode === null) {
      const ready = await Bun.spawn([binary, "server", "check-ready", "--config", "server.toml"], {
        cwd: root, env, stdin: "ignore", stdout: "ignore", stderr: "ignore",
      }).exited;
      if (ready === 0 && existsSync(join(root, "ledger.db"))) {
        using db = new Database(join(root, "ledger.db"), { readonly: true });
        const row = db.query("SELECT count(*) AS total FROM azami_ledger_events").get() as { total: number };
        if (row.total !== 0) throw new Error("The fresh fixture Ledger already has Events.");
        return;
      }
      await Bun.sleep(100);
    }
    throw new Error(`Fixture Server failed before Ready.`);
  } finally {
    if (server.exitCode === null) server.kill("SIGTERM");
    await server.exited;
  }
}

async function rehearse(base: string) {
  const target = process.env.CARGO_TARGET_DIR;
  if (!target || !isAbsolute(target)) throw new Error("Set CARGO_TARGET_DIR to an absolute disposable build directory.");
  const root = init(base);
  const testTmp = mkdtempSync(join(process.platform === "linux" ? "/dev/shm" : "/var/tmp", "azac-test-"));
  let passed = false;
  try {
    const env = { ...process.env, TMPDIR: testTmp, TMP: testTmp, TEMP: testTmp };
    for (const key of Object.keys(env)) {
      if (/^(AZAMI_|HERDR_|CODEX_|CLAUDE_)/.test(key)) delete env[key];
    }
    const stages: [string, string[]][] = [
      ["Owner frames and console", ["-p", "azami", "--bin", "azami", "owned_codex::tests::"]],
      ["Scripted provider and scoped Result tools", ["-p", "azami", "--test", "owned_codex_lifetime", "--test", "owned_mcp"]],
      ["Message read and lookup", ["-p", "azami", "--test", "shared_entry_compat", "message_reads_and_lookup_use_shared_entry", "--", "--skip", "postgres_"]],
      ["Cancellation recovery", ["-p", "azami-server", "--lib", "replacement_server_discovers_unreserved_cancellation_notice"]],
      ["Deferred Task and reconnect", ["-p", "azami-server", "--lib", "deferred_capacity_burst_recovers_once_on_the_same_connection"]],
      ["Managed receipt continuity", ["-p", "azami", "--test", "worker_receipts", "receipt_host_keeps_one_receipt_and_one_input_after_lost_reply_and_child_replacement"]],
      ["Server replacement and receipt replay", ["-p", "azami", "--test", "worker_receipts", "accepted_hook_receipt_recovers_after_server_and_worker_replacement", "--", "--skip", "postgres_"]],
    ];
    for (const [stage, args] of stages) {
      console.log(`\nRehearsal: ${stage}`);
      runOk(["cargo", "test", "--locked", ...args], repo, env);
    }
    const binary = join(target, "debug", "azami");
    await checkServer(root, binary);
    await checkServer(root, binary);
    passed = true;
    console.log("Rehearsal passed. Installed acceptance remains open.");
  } finally {
    if (!passed && existsSync(join(root, "server.log"))) {
      console.error(readFileSync(join(root, "server.log"), "utf8"));
    }
    rmSync(testTmp, { recursive: true });
    rmSync(root, { recursive: true });
  }
}

process.umask(0o077);
const [mode, path, argument, ...args] = Bun.argv.slice(2);
switch (mode) {
  case "init":
    // Keep OpenSSL progress on stderr while stdout returns the fixture path.
    console.log(init(path ?? "/var/tmp"));
    break;
  case "shell": {
    const root = fixture(path);
    const env = profile(root);
    const bin = argument ? realpathSync(argument) : undefined;
    if (bin) env.PATH = `${bin}:${env.PATH}`;
    const child = Bun.spawn(args.length ? args : ["/bin/sh", "-i"], {
      cwd: root, env, stdin: "inherit", stdout: "inherit", stderr: "inherit",
    });
    process.exitCode = await child.exited;
    break;
  }
  case "ledger":
    console.log(JSON.stringify(ledger(fixture(path), requireInput(argument, "the immutable Team ID")), null, 2));
    break;
  case "rehearse":
    await rehearse(path ?? "/var/tmp");
    break;
  default:
    throw new Error("Use init [TEMP_PARENT], shell FIXTURE [BIN_DIR [COMMAND ...]], ledger FIXTURE TEAM_ID, or rehearse [TEMP_PARENT].");
}
