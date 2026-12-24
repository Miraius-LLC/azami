// Collect exit status and wall time, keeping bodies and real identifiers out of evidence.
const [binary, output, group, cohort] = Bun.argv.slice(2);
if (!binary || !output || !["member", "message"].includes(group) || !cohort) {
  throw new Error("Usage: bun live-reads.ts CLI OUTPUT_DIR member|message COHORT");
}
const load = () => Bun.spawnSync(["uptime"]).stdout.toString().trim().split(/load averages?:/).at(-1)?.trim() ?? "";
const rounds = Number(process.env.AZAMI_SURVEY_ROUNDS ?? "22");
const rows = ["cohort\tcase\tindex\texit\tns\tstarted_ms\trows\tdiagnostic"];
const startLoad = load();
async function invoke(args: string[]) {
  const started = Date.now();
  const before = Bun.nanoseconds();
  const child = Bun.spawn([binary, ...args], {stdin: "ignore", stdout: "pipe", stderr: "pipe"});
  const [stdout, stderr, exit] = await Promise.all([
    new Response(child.stdout).text(), new Response(child.stderr).text(), child.exited,
  ]);
  return {stdout, stderr, exit, ns: Bun.nanoseconds() - before, started};
}
async function sample(label: string, args: string[]) {
  for (let index = 0; index < rounds; index++) {
    const {stdout, stderr, exit, ns, started} = await invoke(args);
    const value = exit === 0 && args.includes("--json") ? JSON.parse(stdout) : null;
    const contents = value?.messages ?? value?.result?.messages ?? value?.result?.contexts;
    let diagnostic = "-";
    if (exit !== 0 && args.includes("--json")) {
      try {
        const code = JSON.parse(stderr).code;
        if (typeof code === "string" && /^[a-z0-9_]+$/.test(code)) diagnostic = code;
      } catch {
        diagnostic = "unstructured_failure";
      }
    }
    rows.push([cohort, label, index, exit, ns, started, Array.isArray(contents) ? contents.length : "-", diagnostic].join("\t"));
  }
}
let unavailable: string[] = [];
try {
  if (group === "member") {
    await sample("version", ["--version"]);
    await sample("member-show-self", ["member", "show", "--json"]);
    const own = await invoke(["member", "show", "--json"]);
    const member = own.exit === 0 ? JSON.parse(own.stdout).result.contexts[0]?.actor?.member_id : undefined;
    if (member) await sample("member-show-explicit-self", ["member", "show", member, "--json"]);
    else unavailable.push("member-show-explicit-self");
    await sample("member-show-coordinator", ["member", "show", "coordinator", "--json"]);
    await sample("member-list", ["member", "list", "--json"]);
    const team = process.env.AZAMI_SURVEY_TEAM;
    if (team) await sample("member-list-team", ["member", "list", team, "--json"]);
    else unavailable.push("member-list-team");
  } else {
    const latest = await invoke(["message", "read", "--json"]);
    const sent = await invoke(["message", "list", "--json"]);
    const receivedId = latest.exit === 0 ? JSON.parse(latest.stdout).result.messages[0]?.message_id : undefined;
    const sentId = sent.exit === 0 ? JSON.parse(sent.stdout).messages[0]?.message_id : undefined;
    await sample("message-read-latest", ["message", "read", "--json"]);
    if (receivedId) await sample("message-read-id", ["message", "read", receivedId, "--json"]);
    else unavailable.push("message-read-id");
    const shortId = /^message:message-write-([0-9a-f]{8})[0-9a-f]{56}$/.exec(receivedId ?? "")?.[1];
    if (shortId) await sample("message-read-short-id", ["message", "read", shortId, "--json"]);
    else unavailable.push("message-read-short-id");
    await sample("message-read-history", ["message", "read", "--history", "--json"]);
    const history = await invoke(["message", "read", "--history", "--json"]);
    const continuation = history.exit === 0 ? JSON.parse(history.stdout).result.next_page_token : undefined;
    if (continuation) await sample("message-read-continuation", ["message", "read", "--history", "--page-token", continuation, "--json"]);
    else unavailable.push("message-read-continuation");
    await sample("message-list", ["message", "list", "--json"]);
    await sample("message-list-undelivered", ["message", "list", "--undelivered", "--json"]);
    if (sentId) await sample("message-write-lookup", ["message", "write", "-c", sentId.replace(/^message:/, ""), "--json"]);
    else unavailable.push("message-write-lookup");
  }
} finally {
  await Bun.write(output + "/" + group + "-" + cohort + ".tsv", rows.join("\n") + "\n");
  await Bun.write(output + "/" + group + "-" + cohort + ".conditions.json",
    JSON.stringify({startLoad, endLoad: load(), unavailable}, null, 2) + "\n");
}
