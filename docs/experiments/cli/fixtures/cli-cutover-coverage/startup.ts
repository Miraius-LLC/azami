import { mkdirSync, realpathSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { loadavg } from "node:os";
import { isAbsolute, join } from "node:path";

const [binary, box, roundsText] = Bun.argv.slice(2);
const rounds = Number(roundsText);
const admin = new URL(process.env.AZAMI_TEST_POSTGRES_ADMIN_URL ?? "");
if (!binary || !isAbsolute(binary) || !box || !isAbsolute(box) ||
    admin.hostname !== "127.0.0.1" || !admin.port || !Number.isInteger(rounds)) {
  throw new Error("Supply fixture paths, round count and a disposable loopback database");
}
mkdirSync(box, { mode: 0o700 });
const environment = {
  HOME: box, XDG_CONFIG_HOME: join(box, "xdg"), XDG_DATA_HOME: join(box, "data"),
  XDG_RUNTIME_DIR: join(box, "run"), PATH: "/usr/bin:/bin",
};
for (const path of [environment.XDG_CONFIG_HOME, environment.XDG_DATA_HOME, environment.XDG_RUNTIME_DIR]) {
  mkdirSync(path, { mode: 0o700 });
}
async function port() {
  const listener = createServer();
  await new Promise<void>((resolve) => listener.listen(0, "127.0.0.1", resolve));
  const address = listener.address();
  if (!address || typeof address === "string") throw new Error("Missing fixture port");
  await new Promise<void>((resolve) => listener.close(() => resolve()));
  return address.port;
}
async function stop(child: ReturnType<typeof Bun.spawn>) {
  const timer = setTimeout(() => child.kill("SIGKILL"), 5_000);
  child.kill("SIGTERM");
  await child.exited;
  clearTimeout(timer);
}
async function ready(child: ReturnType<typeof Bun.spawn>, health: number, start: number) {
  while (child.exitCode === null && Bun.nanoseconds() - start < 8e9) {
    const reply = await fetch("http://127.0.0.1:" + health + "/readyz", {
      signal: AbortSignal.timeout(200), keepalive: false,
    }).catch(() => undefined);
    if (reply) {
      await reply.arrayBuffer();
      if (reply.ok) return true;
    }
    await Bun.sleep(15);
  }
  return false;
}
const root = realpathSync(box);
console.log("case\tindex\texit\tns\tload1\tload5\tload15\treason");
for (let round = 0; round <= rounds; round += 1) {
  const api = await port();
  let health = await port();
  while (health === api) health = await port();
  admin.pathname = "/cutover_" + round;
  const file = join(root, "server.toml");
  const base = "listen = \"127.0.0.1:" + api + "\"\nhealth_port = " + health +
    "\ndatabase_url = " + JSON.stringify(admin.toString()) + "\n";
  const startServer = (tag: string) => {
    const log = Bun.file(join(root, tag + "-" + round + ".private"));
    return Bun.spawn([binary, "--lang", "en", "server", "start", "--config", file], {
      cwd: root, env: environment, stdin: "ignore", stdout: log, stderr: log,
    });
  };
  writeFileSync(file, base, { mode: 0o600 });
  const metrics = loadavg().map((value) => value.toFixed(2));
  const start = Bun.nanoseconds();
  const child = startServer("startup");
  try {
    const live = await ready(child, health, start);
    console.log(["server-start-fresh-postgres", round, live ? 0 : child.exitCode ?? -1,
      Bun.nanoseconds() - start, ...metrics, live ? "" : "not-ready"].join("\t"));
  } finally {
    await stop(child);
  }
}
