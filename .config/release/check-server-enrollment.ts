import { enrollmentTerminal } from "../enrollment-terminal";

// Drive the public terminal prompts in the release image. Never print the
// enrollment transcript, which contains the one-use code and phrase.
const [container, origin] = Bun.argv.slice(2);
if (!container || !origin) throw new Error("Expected the Server container and HTTPS origin");

const environment = [
  "-e", "HOME=/fixture/state",
  "-e", "XDG_CONFIG_HOME=/fixture/state/config",
  "-e", "XDG_DATA_HOME=/fixture/state/data",
  "-e", `AZAMI_SERVER_URL=${origin}`,
];
const command = (args: string[], interactive = false) => [
  "docker", "exec", ...(interactive ? ["-it"] : ["-i"]),
  ...environment, container, "azami", "--lang", "en", ...args,
];
const { enroll, terminal, close } = enrollmentTerminal(command);

async function run(args: string[]) {
  const process = Bun.spawn(command(args), {
    stdin: "ignore",
    stdout: "pipe",
    stderr: "pipe",
  });
  const [stdout, stderr, exit] = await Promise.all([
    new Response(process.stdout).text(), new Response(process.stderr).text(), process.exited,
  ]);
  return { stdout, stderr, exit };
}

async function checked(args: string[]) {
  const result = await run(args);
  if (result.exit !== 0) throw new Error(`Command failed (${result.exit}): ${args.join(" ")}\n${result.stderr}`);
  return result.stdout;
}

async function check() {
  const config = "/fixture/server.toml";
  const trust = await checked(["server", "trust-export", origin, "--config", config]);
  const trustPath = "/fixture/state/trust.json";
  const copy = Bun.spawnSync(
    ["docker", "exec", "-i", container, "sh", "-c", 'umask 077; cat > "$1"', "sh", trustPath],
    { stdin: new TextEncoder().encode(trust), stdout: "ignore", stderr: "pipe" },
  );
  if (copy.exitCode !== 0) throw new Error("Could not stage the CA export for import");
  await checked(["worker", "trust-import", trustPath]);
  const first = await enroll(["login", origin], ["server", "admin", "approve", "--config", config]);
  await first.complete();
  console.log("Client enrollment and protected selection succeeded");

  const restart = Bun.spawnSync(["docker", "restart", "--timeout", "12", container], { timeout: 20_000 });
  if (restart.exitCode !== 0) throw new Error("Server restart failed");
  for (let attempt = 0; ; attempt++) {
    if ((await run(["server", "check-ready", "--config", config])).exit === 0) break;
    if (attempt === 30) throw new Error("Server did not become ready after restart");
    await Bun.sleep(1_000);
  }
  const settings = JSON.parse(await checked(["--json", "config", "explain"]));
  if (settings.result.credential_source !== "protected_file") throw new Error("No saved Client selected");
  await checked(["--json", "team", "list", "--operator"]);
  console.log("Noninteractive Operator read succeeded after Server restart");

  const workerRequest = await enroll(["worker", "join", origin], ["approve", origin]);
  const [, node] = await workerRequest.expect(/Register Worker Node ([A-Za-z0-9:_-]+)\./);
  await workerRequest.complete();
  const worker = terminal(["worker", "start"]);
  await worker.expect(/Worker connected and running\./);
  worker.input("\u0003");
  await worker.complete();
  await checked(["--json", "worker", "revoke", origin, node]);
  const refused = await run(["--json", "worker", "start"]);
  const denial = JSON.parse(refused.stderr.trim().split("\n").at(-1)!);
  if (refused.exit !== 12 || denial.diagnostic?.reason !== "remote_credential_rejected") {
    throw new Error(`Revoked Worker reconnect exited ${refused.exit} (${denial.code}: ${denial.diagnostic?.reason})`);
  }
  console.log("Worker enrollment, connection, revocation and rejection succeeded");
}

let watchdog: ReturnType<typeof setTimeout> | undefined;
try {
  await Promise.race([
    check(),
    new Promise<never>((_, reject) => {
      watchdog = setTimeout(() => reject(new Error("Enrollment acceptance timed out")), 90_000);
    }),
  ]);
} finally {
  clearTimeout(watchdog);
  close();
}
