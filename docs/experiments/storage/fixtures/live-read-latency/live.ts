const [profiled, installed, team, knownCommand] = process.argv.slice(2);
if (!profiled || !installed || !team) throw Error("Usage: bun live.ts PROFILED_CLI INSTALLED_CLI TEAM [OWN_MESSAGE_COMMAND]");
const unknown = "message-write-" + "0".repeat(64);
const commands = [
  ["show", ["team", "show", "--team", team]],
  ["list", ["task", "list", "--team", team]],
  ["lookup", ["message", "write", "--team", team, "--command-id", knownCommand ?? unknown]],
] as const;

for (let round = 0; round < 16; round++) {
  const control = round % 4 === 3;
  const versionStarted = performance.now();
  const version = Bun.spawnSync([installed, "--version"], { stdout: "ignore", stderr: "ignore" });
  console.log("PROFILE_COMMAND", `live:version:${round}`, version.exitCode, Math.round((performance.now() - versionStarted) * 1e6), "ok");
  for (let offset = 0; offset < commands.length; offset++) {
    const [op, args] = commands[(round + offset) % commands.length];
    const label = `live:${op}:${round}`;
    const start = performance.now();
    const child = Bun.spawn([control ? installed : profiled, "--json", ...args], {
      env: { ...process.env, AZAMI_READ_PROBE: control ? undefined : "1", AZAMI_READ_PROBE_DELAY_MS: undefined },
      stdin: "ignore", stdout: "pipe", stderr: "pipe",
    });
    const [stdout, stderr, exit] = await Promise.all([child.stdout.text(), child.stderr.text(), child.exited]);
    const elapsed = Math.round((performance.now() - start) * 1e6);
    for (const line of stderr.split("\n")) {
      if (/^PROFILE_(RPC|CONNECTION|LOCAL) [a-zA-Z0-9_]+ [\d ]+(true|false)?$/u.test(line)) {
        console.log("PROFILE_CLIENT", label, line.trimEnd());
      }
    }
    let code = exit === 0 ? "ok" : "other";
    if (exit !== 0) {
      for (const payload of [stderr.split("\n").filter(line => !line.startsWith("PROFILE_")).join("\n"), stdout]) {
        try {
          const parsed = JSON.parse(payload);
          const candidate = parsed.code ?? parsed.error?.code;
          if (typeof candidate === "string" && /^[a-z_]+$/u.test(candidate)) code = candidate;
        } catch {
          // The executable can return diagnostics on either channel.
        }
      }
    }
    console.log("PROFILE_COMMAND", label, exit, elapsed, code, control ? "control" : "measured");
    const expected = op === "lookup" && !knownCommand ? code === "message_outcome_unavailable" : exit === 0;
    if (!expected) throw Error("Unexpected result class. No response body retained.");
  }
}
