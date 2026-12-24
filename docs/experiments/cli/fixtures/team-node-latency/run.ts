import { join } from "node:path";
import { mkdirSync, writeFileSync } from "node:fs";

const [mode, cli, output] = process.argv.slice(2);
if (!mode || !cli || !output) throw Error("Usage: bun run.ts MODE CLI OUTPUT");
const privateRoot = process.env.AZAMI_SURVEY_HOME;
type Case = [string, string[]];
const cases: Case[] = [];
const add = (name: string, ...args: string[]) =>
  cases.push([name, args]);


if (mode === "live") {
  add("team-show-seated", "--json", "team", "show");
  add("team-list-seated", "--json", "team", "list");
  add("node-show-service", "--json", "node", "show");
  if (process.env.AZAMI_SURVEY_TEAM_ID) add("team-show-explicit-id", "--json", "team", "show", process.env.AZAMI_SURVEY_TEAM_ID);
  add("team-show-unknown", "--json", "team", "show", "azami-latency-no-such-team");
  if (process.env.AZAMI_SURVEY_INCLUDE_MEMBER === "1") {
    add("member-show-seated", "--json", "member", "show");
    add("member-list-seated", "--json", "member", "list");
  }
} else if (mode === "follow-up-reads") {
  add("message-list", "--json", "message", "list");
  add("message-list-undelivered", "--json", "message", "list", "--undelivered");
  if (process.env.AZAMI_SURVEY_MESSAGE_COMMAND) {
    add("message-write-lookup", "--json", "message", "write", "-c", process.env.AZAMI_SURVEY_MESSAGE_COMMAND);
  }
  add("task-list", "--json", "task", "list");
  add("task-read-invalid-id", "--json", "task", "read", "not-a-task");
  add("help-task", "task", "--help");
  for (const action of ["create", "write", "read", "wait", "close"]) {
    add("help-task-" + action, "task", action, "--help");
  }
} else if (mode === "team-show-diagnostic") {
  add("team-show-unknown", "--json", "team", "show", "azami-latency-no-such-team");
  add("team-show-unknown-id", "--json", "team", "show", "run:azami-latency-no-such-team");
  if (process.env.AZAMI_SURVEY_TEAM_ID) {
    add("team-show-explicit-id", "--json", "team", "show", process.env.AZAMI_SURVEY_TEAM_ID);
  }
} else if (mode === "unseated") {
  add("team-list", "--json", "team", "list");
  add("member-list", "--json", "member", "list");
  if (process.env.AZAMI_SURVEY_TEAM_ID) {
    add("member-list-explicit-id", "--json", "member", "list", process.env.AZAMI_SURVEY_TEAM_ID);
  }
} else if (mode === "admin-read") {
  add("server-node-list", "--json", "server", "node", "list");
} else if (mode === "local") {
  if (!privateRoot) throw Error("AZAMI_SURVEY_HOME is required");
  add("root-empty");
  add("cli-startup-version", "--version");
  add("help-root", "help");
  add("help-setup-index", "help", "setup");
  for (const path of [
    "team", "team create", "team show", "team list", "team close", "team rename",
    "node", "node add", "node show", "node delete",
    "server node", "server node list", "server node add", "server node delete", "server node cancel",
    "setup", "skills", "skills install", "skills read", "skills show", "skills uninstall",
  ]) add("help-" + path.replaceAll(" ", "-"), ...path.split(" "), "--help");
  add("completion-unsupported-probe", "completion", "zsh");
  add("team-bare-group", "team");
  add("node-bare-group", "node");
  add("server-node-bare-group", "server", "node");
  add("skills-bare-group", "skills");
  add("skills-read-empty-role", "skills", "read");
  add("skills-read-coordinator", "skills", "read", "coordinator");
  add("skills-read-member", "skills", "read", "member");
  add("skills-show-local", "--json", "skills", "show");
  add("skills-install-local", "--json", "skills", "install", "--agent", "codex");
  add("setup-agent-local", "--json", "setup", "--yes", "--agent", "codex");
  add("skills-uninstall-local", "--json", "skills", "uninstall", "--agent", "codex");
  add("setup-noninteractive-refusal", "--json", "setup");
  add("node-add-needs-terminal", "--json", "node", "add", "https://127.0.0.1:49871");
  add("server-node-add-needs-terminal", "--json", "server", "node", "add");
  add("node-add-invalid-origin", "--json", "node", "add", "not-a-url");
} else if (mode === "service-component") {
  if (process.getuid === undefined) throw Error("requires a local Unix user");
  add("phase-node-show-launchctl", "print", `gui/${process.getuid()}/org.azami.worker`);
} else throw Error("unknown cohort");

const lines = ["case\tindex\texit\tns\tcode"];
const save = () => writeFileSync(output, lines.join("\n") + "\n", { mode: 0o600 });
const start = performance.now();
const run = (sample: Case, index: number) => {
  const [name, args] = sample;
  const home = mode === "local"
    ? join(privateRoot!, name === "setup-agent-local" ? "setup" : "local", String(index))
    : undefined;
  if (home) {
    mkdirSync(join(home, ".codex"), { recursive: true, mode: 0o700 });
    mkdirSync(join(home, "runtime"), { recursive: true, mode: 0o700 });
  }
  const env = home ? {
    HOME: home, XDG_CONFIG_HOME: join(home, "config"), XDG_STATE_HOME: join(home, "state"),
    XDG_DATA_HOME: join(home, "data"), XDG_RUNTIME_DIR: join(home, "runtime"),
    CODEX_HOME: join(home, ".codex"), PATH: "/usr/bin:/bin",
  } : process.env;
  const started = performance.now();
  const result = Bun.spawnSync(mode === "service-component" ? [cli, ...args] : [cli, "--lang", "en", ...args], {
    env, cwd: home,
    stdin: "ignore", stdout: "pipe", stderr: "pipe", timeout: 5500,
  });
  const elapsed = Math.round((performance.now() - started) * 1e6);
  let code = "";
  if (result.exitCode !== 0) {
    try { code = JSON.parse(result.stderr.toString()).code ?? ""; }
    catch { code = result.stderr.toString().match(/^([a-z][a-z0-9_]+):/m)?.[1] ?? ""; }
  }
  if (!/^[a-z0-9_]*$/.test(code)) code = "";
  lines.push([name, index, result.exitCode ?? -1, elapsed, code || "-"].join("\t"));
};
for (const index of [-2, -1, ...Array.from({ length: Number(process.env.AZAMI_SURVEY_ROUNDS ?? "20") }, (_, i) => i)]) {
  for (const sample of cases) {
    if (performance.now() - start > 110000) { save(); process.exit(124); }
    run(sample, index);
  }
}
save();
