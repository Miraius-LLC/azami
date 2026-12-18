// Run OpenSpec with the version pinned by this repository.
const env = { ...process.env, OPENSPEC_TELEMETRY: "0" };

async function pinnedVersion(): Promise<string> {
  try {
    const pin = await Bun.file(new URL("./openspec-ci.json", import.meta.url)).json();
    if (typeof pin?.version === "string" && /^\d+\.\d+\.\d+$/.test(pin.version)) {
      return pin.version;
    }
  } catch {
    // Missing, unreadable and malformed pins have the same diagnosis.
  }
  console.error("openspec_ci_pin_invalid: Check the version in .config/openspec-ci.json.");
  process.exit(2);
}

function matchingLocal(version: string): string | null {
  if (env.OPENSPEC_CI === "1" || env.GITHUB_ACTIONS === "true") return null;
  const executable = Bun.which("openspec");
  if (executable === null) return null;
  try {
    const result = Bun.spawnSync([executable, "--version"], {
      env,
      stdin: "ignore",
      stdout: "pipe",
      stderr: "ignore",
    });
    return result.success && result.stdout.toString().replace(/(?:\r?\n)+$/, "") === version
      ? executable
      : null;
  } catch {
    return null;
  }
}

const version = await pinnedVersion();
const local = matchingLocal(version);
const args = process.argv.slice(2);
let command: string[];
if (local !== null) {
  command = [local, ...args];
} else {
  const bunx = Bun.which("bunx");
  if (bunx === null) {
    console.error("Run mise install and invoke the check through mise exec to use bunx.");
    process.exit(127);
  }
  command = [bunx, "--bun", `@fission-ai/openspec@${version}`, ...args];
}

const child = Bun.spawn(command, {
  env,
  cwd: process.cwd(),
  stdin: "inherit",
  stdout: "inherit",
  stderr: "inherit",
});
process.exit(await child.exited);
