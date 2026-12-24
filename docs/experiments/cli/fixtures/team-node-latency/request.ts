import { join } from "node:path";
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";

const [cli, root, output, driver] = process.argv.slice(2);
const rounds = Number(process.env.AZAMI_SURVEY_ROUNDS ?? "20");
const lines = ["case\tindex\texit\tns\tcode"];
const database = readFileSync(join(root, "database"), "utf8").trim();
const url = new URL(database);
if (url.hostname !== "127.0.0.1" || url.pathname !== "/azami_survey") {
  throw Error("the requester benchmark requires its disposable local database");
}
const homes = mkdtempSync(join(root, "request-cohort-"));
const started = performance.now();
for (let index = -2; index < rounds; index++) {
  const home = join(homes, String(index));
  const runtime = join(home, "run");
  mkdirSync(runtime, { recursive: true, mode: 0o700 });
  // The canceled terminal invocation can leave a pending request. Retire
  // fixture-origin attempts outside timing using the Server's normal CLI.
  const pending = Bun.spawnSync(["psql", database, "-XAt", "-v", "ON_ERROR_STOP=1", "-c",
    "SELECT id FROM azami_enrollment_attempts WHERE origin = 'https://127.0.0.1:49871' AND state = 1"], {
    stdin: "ignore", stdout: "pipe", stderr: "ignore", timeout: 1500,
  });
  if (pending.exitCode !== 0) throw Error("could not list disposable pending requests");
  for (const id of pending.stdout.toString().trim().split("\n").filter(Boolean)) {
    if (!/^[a-zA-Z0-9:_-]+$/.test(id)) throw Error("unexpected attempt identity");
    const cancel = Bun.spawnSync([cli, "--lang", "en", "--json", "server", "node", "cancel", id,
      "--config", join(root, "server-canonical.toml")], {
      env: {
        PATH: "/usr/bin:/bin", HOME: join(root, "home"), XDG_CONFIG_HOME: join(root, "config"),
        XDG_STATE_HOME: join(root, "state"), XDG_DATA_HOME: join(root, "data"),
        XDG_RUNTIME_DIR: join(root, "runtime"),
      },
      stdin: "ignore", stdout: "ignore", stderr: "ignore", timeout: 1500,
    });
    if (cancel.exitCode !== 0) throw Error("could not cancel the disposable request");
  }
  const reset = Bun.spawnSync(["psql", database, "-X", "-v", "ON_ERROR_STOP=1", "-c",
    "DELETE FROM azami_enrollment_budget WHERE kind = 'start'"], {
    stdin: "ignore", stdout: "ignore", stderr: "ignore", timeout: 1500,
  });
  if (reset.exitCode !== 0) throw Error("could not reset the disposable rate counters");
  const phaseStart = performance.now();
  const result = Bun.spawnSync(["/usr/bin/expect", driver, cli], {
    cwd: home,
    env: {
      PATH: "/usr/bin:/bin", HOME: home, XDG_RUNTIME_DIR: runtime,
      XDG_CONFIG_HOME: join(home, "config"), XDG_STATE_HOME: join(home, "state"),
      XDG_DATA_HOME: join(home, "data"), SSL_CERT_FILE: join(root, "ca.pem"),
    },
    stdin: "ignore", stdout: "pipe", stderr: "pipe", timeout: 6500,
  });
  const phase = result.stdout.toString().trim().match(/^(\d+)\t(\d+)$/);
  if (result.exitCode === 0 && phase) {
    lines.push(["node-add-to-approval-prompt", index, phase[1], Number(phase[2]) * 1000,
      "fixture_cancel_after_prompt"].join("\t"));
  } else {
    lines.push(["node-add-preapproval-fixture-error", index, result.exitCode ?? -1, Math.round((performance.now() - phaseStart) * 1e6),
      "fixture_failed_to_observe_prompt"].join("\t"));
  }
  if (performance.now() - started > 20000) break;
}
writeFileSync(output, lines.join("\n") + "\n", { mode: 0o600 });
