import { copyFileSync, chmodSync, mkdirSync } from "node:fs";
import { loadavg } from "node:os";
import { dirname, isAbsolute, join } from "node:path";

const [stock, service, sandbox, cohort] = Bun.argv.slice(2);
if (![stock, service, sandbox].every((path) => path && isAbsolute(path))) {
  throw new Error("Supply three absolute paths");
}
if (cohort !== "agent" && cohort !== "claude" && cohort !== "setup" && cohort !== "plugin") {
  throw new Error("Choose agent, claude, setup, or plugin");
}
if ((cohort === "setup" || cohort === "plugin") && !(await Bun.file(service).text()).includes("org.azami.test.writes-latency")) {
  throw new Error("A dedicated launchd label is required");
}

mkdirSync(sandbox, { mode: 0o700 });
const loads = () => loadavg().map((value) => value.toFixed(2));
console.log("case\tindex\texit\tns\tload1\tload5\tload15\tready_ns\taction_ns");
const rounds = Number(process.env.AZAMI_WRITES_LOCAL_ROUNDS ?? (cohort === "plugin" ? 20 : 10));
for (let round = 0; round <= rounds; round += 1) {
  const home = join(sandbox, String(round));
  const runtime = join(home, "run");
  const bin = join(home, "bin");
  for (const path of [home, runtime, bin]) mkdirSync(path, { mode: 0o700 });
  const env: Record<string, string> = {
    HOME: home, XDG_CONFIG_HOME: join(home, "xdg"), XDG_DATA_HOME: join(home, "data"),
    XDG_RUNTIME_DIR: runtime, CODEX_HOME: join(home, ".codex"),
    PATH: bin + ":/usr/bin:/bin", AZAMI_LANG: "en", TERM: "xterm-256color",
  };
  if (process.env.AZAMI_WRITES_TRACE) env.AZAMI_RESTART_PHASES = "1";
  if (cohort === "plugin") {
    const herdr = join(bin, "herdr");
    copyFileSync(join(import.meta.dir, "../command-latency-baseline/herdr-fixture.sh"), herdr);
    chmodSync(herdr, 0o700);
    const load = loads();
    const start = Bun.nanoseconds();
    const child = Bun.spawn([service, "--lang", "en", "--json", "plugin", "install", "herdr"], {
      cwd: home, env, stdin: "ignore", stdout: "pipe", stderr: "pipe",
    });
    const timer = setTimeout(() => child.kill("SIGKILL"), 30_000);
    const [output, error, exit] = await Promise.all([child.stdout.text(), child.stderr.text(), child.exited]);
    clearTimeout(timer);
    console.log(["plugin-install", round, exit, Bun.nanoseconds() - start, ...load, "NA", "NA"].join("\t"));
    for (const line of error.split("\n")) {
      if (line.startsWith("restart_phase\t")) console.error("phase\tplugin-install\t" + round + "\t" + line.slice("restart_phase\t".length));
    }
    if (exit !== 0) console.error(error || output);
    continue;
  }

  const provider = join(bin, cohort === "claude" ? "claude" : "codex");
  if (cohort === "setup") mkdirSync(env.CODEX_HOME, { mode: 0o700 });
  await Bun.write(provider, cohort === "agent" ? `#!/bin/sh
set -eu
[ "$*" = "app-server --listen stdio://" ]
while IFS= read -r line; do
    case "$line" in
        *'"method":"initialize"'*) printf '%s\\n' '{"id":1,"result":{}}' ;;
        *'"method":"initialized"'*) ;;
        *'"method":"thread/start"'*) printf '%s\\n' '{"id":2,"result":{"thread":{"id":"fixture-thread"}}}' ;;
        *) exit 1 ;;
    esac
done
` : cohort === "claude" ? `#!/bin/sh
set -eu
test "$1" = --session-id
test "$3" = --settings
case "$4" in *SessionStart*startup*) ;; *) exit 2 ;; esac
printf '{"hook_event_name":"SessionStart","source":"startup","session_id":"%s"}' "$2" |
    "$FIXTURE_AZAMI" --azami-managed-claude-start
/bin/stty -echo
printf 'Fixture Claude child ready\\n'
IFS= read -r line
test "$line" = /exit
printf 'Fixture Claude input accepted\\n'
` : "#!/bin/sh\nexit 1\n");
  chmodSync(provider, 0o700);
  if (cohort === "agent") env.HERDR_PANE_ID = "fixture-pane";
  if (cohort === "claude") env.FIXTURE_AZAMI = stock;
  let output = "";
  let firstReady = 0;
  let actionAt = 0;
  let stage = 0;
  const load = loads();
  const start = Bun.nanoseconds();
  const child = Bun.spawn(cohort === "agent"
    ? [stock, "--lang", "en", "agent", "create", "codex"]
    : cohort === "claude" ? [stock, "--lang", "en", "agent", "create", "claude"] : [service, "setup"], {
    cwd: home, env,
    terminal: {
      cols: 92, rows: 28,
      data(terminal, data) {
        output += Buffer.from(data).toString();
        const plain = output.replace(/\x1b\[[0-?]*[ -/]*[@-~]/g, "");
        if (cohort === "agent" && stage === 0 && plain.includes("Codex conversation ready")) {
          stage = 2;
          firstReady = actionAt = Bun.nanoseconds();
          terminal.write("/exit\n");
        } else if (cohort === "claude" && stage === 0 && plain.includes("Fixture Claude child ready")) {
          stage = 1;
          firstReady = actionAt = Bun.nanoseconds();
          terminal.write("/exit\n");
        } else if (cohort === "claude" && stage === 1 && plain.includes("Press Ctrl+C to leave.")) {
          if (plain.includes("Fixture Claude input accepted") && plain.includes("Claude Code startup verified.")) {
            stage = 2;
          }
          terminal.write("\x03");
        } else if (cohort === "setup" && stage === 0 && plain.includes("Esc")) {
          stage = 1;
          firstReady = Bun.nanoseconds();
          terminal.write("\r");
        } else if (cohort === "setup" && stage === 1 && plain.includes("Enter Install and save")) {
          stage = 2;
          actionAt = Bun.nanoseconds();
          terminal.write("\r");
        }
      },
    },
  });
  const timer = setTimeout(() => child.kill("SIGKILL"), 12_000);
  const code = await child.exited;
  clearTimeout(timer);
  child.terminal?.close();
  const stop = Bun.nanoseconds();
  const exit = code !== 0 ? code : stage === 2 ? 0 : 98;
  const name = cohort === "agent" ? "agent-create-codex" : cohort === "claude" ? "agent-create-claude" : "setup";
  console.log([name, round, exit,
    stop - start, ...load, firstReady && firstReady - start, actionAt && stop - actionAt].join("\t"));
  if (exit !== 0) {
    await Bun.write(join(home, "capture.private"), output);
    throw new Error("Interactive fixture did not complete");
  }
}
