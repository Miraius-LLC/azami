import { chmodSync, copyFileSync, mkdirSync } from "node:fs";
import { loadavg } from "node:os";
import { dirname, isAbsolute, join } from "node:path";

const [binary, scratch] = Bun.argv.slice(2);
if (!binary || !scratch || !isAbsolute(binary) || !isAbsolute(scratch)) {
  throw new Error("Supply absolute binary and scratch directory paths");
}
const serviceBinary = join(dirname(binary), "azami-service");
if (!(await Bun.file(serviceBinary).exists()) ||
    !(await Bun.file(serviceBinary).text()).includes("org.azami.test.cli-cutover-latency")) {
  throw new Error("Plugin cases require the dedicated LaunchAgent-label binary");
}
const provider = join(import.meta.dir, "../command-latency-baseline/herdr-fixture.sh");
mkdirSync(scratch, { mode: 0o700 });

console.log("case\tindex\texit\tns\tload1\tload5\tload15\treason");
for (let round = 0; round <= 20; round += 1) {
  const home = join(scratch, String(round));
  const paths = { home, config: join(home, "xdg"), data: join(home, "data"), runtime: join(home, "run"), bin: join(home, "bin") };
  for (const path of Object.values(paths)) mkdirSync(path, { mode: 0o700 });
  const codex = join(home, ".codex");
  const claude = join(home, ".claude");
  mkdirSync(codex, { mode: 0o700 });
  mkdirSync(claude, { mode: 0o700 });
  copyFileSync(provider, join(paths.bin, "herdr"));
  chmodSync(join(paths.bin, "herdr"), 0o700);
  const cases = [
    ["config-show", "config", "show"],
    ["skills-show", "skills", "show"],
    ["skills-read-all", "skills", "read"],
    ["skills-read-member", "skills", "read", "member"],
    ["skills-read-coordinator", "skills", "read", "coordinator"],
    ["skills-install-codex", "skills", "install", "--agent", "codex"],
    ["skills-uninstall-codex", "skills", "uninstall", "--agent", "codex"],
    ["skills-install-claude", "skills", "install", "--agent", "claude"],
    ["skills-uninstall-claude", "skills", "uninstall", "--agent", "claude"],
    ["hooks-install-codex", "hooks", "install", "--agent", "codex"],
    ["hooks-uninstall-codex", "hooks", "uninstall"],
    ["hooks-install-claude", "hooks", "install", "--agent", "claude"],
    ["hooks-uninstall-claude", "hooks", "uninstall"],
    ["plugin-install", "plugin", "install", "herdr"],
    ["plugin-uninstall", "plugin", "uninstall", "herdr"],
  ];
  for (const [name, ...args] of cases) {
    const load = loadavg().map((value) => value.toFixed(2));
    const start = Bun.nanoseconds();
    const selected = args[0] === "plugin" ? serviceBinary : binary;
    const child = Bun.spawn([selected, "--lang", "en", "--json", ...args], {
      cwd: home,
      env: {
        HOME: home, XDG_CONFIG_HOME: paths.config, XDG_DATA_HOME: paths.data,
        XDG_RUNTIME_DIR: paths.runtime, CODEX_HOME: codex,
        TMPDIR: paths.runtime, PATH: paths.bin + ":/usr/bin:/bin",
      },
      stdin: "ignore", stdout: "pipe", stderr: "pipe",
    });
    const timer = setTimeout(() => child.kill("SIGKILL"), 10_000);
    const [out, err, exit] = await Promise.all([child.stdout.text(), child.stderr.text(), child.exited]);
    const ns = Bun.nanoseconds() - start;
    clearTimeout(timer);
    let reason = "";
    if (exit !== 0) {
      try {
        const data = JSON.parse(err || out);
        reason = String(data.error?.code ?? data.code ?? "").replace(/[^a-z0-9_-]/g, "");
      } catch {
        reason = "non-json-refusal";
      }
    }
    console.log([name, round, exit, ns, ...load, reason].join("\t"));
  }
}
