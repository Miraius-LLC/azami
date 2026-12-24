import { existsSync, mkdirSync, realpathSync } from "node:fs";
import { createServer } from "node:net";
import { loadavg } from "node:os";
import { join } from "node:path";

const [base, candidate, directory, roundsArg, mode, openssl] = Bun.argv.slice(2);
mkdirSync(directory, { mode: 0o700 });
const root = realpathSync(directory);
const admin = new URL(process.env.AZAMI_TEST_POSTGRES_ADMIN_URL!);
if (admin.hostname !== "127.0.0.1" || !admin.port) throw Error("Use a disposable loopback Ledger");
admin.pathname = "/server_pair";
const runtime = join(root, "run");
mkdirSync(runtime, { mode: 0o700 });
const cert = join(root, "fixture.pem");
const key = join(root, "fixture-key.pem");
const create = Bun.spawnSync([openssl, "req", "-x509", "-newkey", "ec",
  "-pkeyopt", "ec_paramgen_curve:prime256v1", "-noenc", "-days", "1", "-subj",
  "/CN=127.0.0.1", "-addext", "subjectAltName=IP:127.0.0.1",
  "-keyout", key, "-out", cert], { cwd: root, env: { HOME: root, PATH: "/usr/bin:/bin" } });
if (create.exitCode !== 0) throw Error("Could not generate the local TLS fixture");
async function freePort(): Promise<number> {
  const socket = createServer();
  await new Promise<void>((resolve) => socket.listen(0, "127.0.0.1", resolve));
  const addr = socket.address();
  if (!addr || typeof addr === "string") throw Error("Fixture failed to bind");
  await new Promise<void>((resolve) => socket.close(() => resolve()));
  return addr.port;
}
const api = await freePort();
let health = await freePort();
while (health === api) health = await freePort();
const config = join(root, "server.toml");
const instance = join(runtime, "enrollment.instance");
await Bun.write(config, `listen = "127.0.0.1:${api}"
health_port = ${health}
database_url = ${JSON.stringify(admin.toString())}
tls_cert = ${JSON.stringify(cert)}
tls_key = ${JSON.stringify(key)}
[enrollment_admin]
runtime_directory = ${JSON.stringify(runtime)}
https_origin = "https://127.0.0.1:${api}"
bootstrap_sha256 = "${"12".repeat(32)}"
`);
const env = { HOME: root, XDG_RUNTIME_DIR: runtime, PATH: "/usr/bin:/bin" };
const args = (binary: string, verb: string) => [binary, "--json", "server", verb, "--config", config];
async function waitReady(process: ReturnType<typeof Bun.spawn>, previous?: string): Promise<string> {
  const deadline = performance.now() + 15_000;
  while (performance.now() < deadline && process.exitCode === null) {
    const current = await Bun.file(instance).text().catch(() => "");
    if (current && current !== previous) {
      const response = await fetch("http://127.0.0.1:" + health + "/readyz",
        { keepalive: false, signal: AbortSignal.timeout(250) }).catch(() => null);
      if (response?.ok) {
        await response.arrayBuffer();
        return current;
      }
    }
    await Bun.sleep(15);
  }
  throw Error("The disposable Server did not reach a new Ready instance");
}
const load = () => loadavg().map((value) => value.toFixed(2)).join(" ");
for (let pair = 0; pair <= Number(roundsArg); pair += 1) {
  const order = pair % 2 === 0 ? ["base", "candidate"] : ["candidate", "base"];
  for (const arm of order) {
    const binary = arm === "base" || mode === "aa" ? base : candidate;
    const logs = ["stdout", "stderr"].map((stream) => Bun.file(join(root, `${pair}-${arm}-${stream}.private`)));
    const server = Bun.spawn(args(binary, "start"), { cwd: root, env, stdout: logs[0], stderr: logs[1] });
    try {
      const first = await waitReady(server);
      for (const verb of ["restart", "stop"] as const) {
        const before = load();
        const start = Bun.nanoseconds();
        const child = Bun.spawn(args(binary, verb), { cwd: root, env, stdout: "pipe", stderr: "pipe" });
        const limit = setTimeout(() => child.kill("SIGKILL"), 15_000);
        const [out, err, code] = await Promise.all([child.stdout.text(), child.stderr.text(), child.exited]);
        clearTimeout(limit);
        const accepted = Bun.nanoseconds();
        const after = load();
        console.log(["sample", "server-" + verb, pair, arm, code, accepted - start, before, after].join("\t"));
        if (code !== 0) throw Error(err);
        const result = JSON.parse(out).result;
        if (result.status !== "accepted" || result.action !== verb) throw Error("Incorrect acknowledgement");
        if (verb === "restart") await waitReady(server, first);
        else {
          const timer = setTimeout(() => server.kill("SIGKILL"), 15_000);
          const status = await server.exited;
          clearTimeout(timer);
          if (status !== 0 || existsSync(instance)) throw Error("Fixture Server did not stop cleanly");
        }
        console.log(["complete", "server-" + verb, pair, arm, Bun.nanoseconds() - start].join("\t"));
      }
    } finally {
      if (server.exitCode === null) server.kill("SIGKILL");
      await server.exited;
    }
  }
}
