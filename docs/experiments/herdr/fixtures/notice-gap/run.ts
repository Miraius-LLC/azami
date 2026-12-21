import { connect, type Socket } from "node:net";
import { mkdirSync, mkdtempSync, rmSync } from "node:fs";

const [herdr, mode = "before", probe] = process.argv.slice(2);
const checkOrdering = process.env.HERDR_GAP_CHECK_ORDERING === "1";
const sessionStart = process.env.HERDR_GAP_SESSION_START === "1";
if (!herdr?.startsWith("/") || !["before", "after"].includes(mode)) {
  throw Error("usage: bun run.ts /absolute/path/to/herdr before|after");
}
const root = mkdtempSync("/tmp/az-hg-");
const name = "gap-fixture";
const socketPath = root + "/config/herdr/sessions/" + name + "/herdr.sock";
const env = {
  HOME: root,
  XDG_CONFIG_HOME: root + "/config",
  XDG_DATA_HOME: root + "/data",
  XDG_STATE_HOME: root + "/state",
  XDG_RUNTIME_DIR: root + "/runtime",
  XDG_CACHE_HOME: root + "/cache",
  SHELL: "/bin/sh",
  PATH: "/usr/bin:/bin",
  TERM: "xterm",
};
mkdirSync(env.XDG_RUNTIME_DIR, { mode: 0o700 });
const subprocess = Bun.spawn([herdr, "--session", name, "server"], {
  env,
  cwd: root,
  stdin: "ignore",
  stdout: Bun.file(root + "/server.log"),
  stderr: Bun.file(root + "/server-error.log"),
});
let nextId = 0;
const sockets = new Set<Socket>();
const clock = () => performance.now();
const elapsed = (now: number, start: number) => Math.round((now - start) * 1000) / 1000;
type Frame = Record<string, any>;

async function wire(): Promise<Socket> {
  const socket = connect({ path: socketPath });
  sockets.add(socket);
  socket.on("close", () => sockets.delete(socket));
  return await new Promise((resolve, reject) => {
    socket.once("error", reject);
    socket.once("connect", () => resolve(socket));
  });
}

function frames(socket: Socket, accept: (frame: Frame) => void) {
  let partial = "";
  socket.setEncoding("utf8");
  socket.on("data", (chunk: string) => {
    partial += chunk;
    for (let end = partial.indexOf("\n"); end !== -1; end = partial.indexOf("\n")) {
      const line = partial.slice(0, end);
      partial = partial.slice(end + 1);
      if (line) accept(JSON.parse(line));
    }
  });
}

async function call(socket: Socket, method: string, params: Frame): Promise<Frame> {
  const id = "req-" + ++nextId;
  return await new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(Error("timeout: " + method)), 3000);
    frames(socket, frame => {
      if (frame.id !== id) return;
      clearTimeout(timer);
      if (frame.error) reject(Error(`${method}: ${JSON.stringify(frame.error)}`));
      else resolve(frame.result);
    });
    socket.write(JSON.stringify({ id, method, params }) + "\n");
  });
}

async function request(method: string, params: Frame = {}): Promise<Frame> {
  const socket = await wire();
  try {
    return await call(socket, method, params);
  } finally {
    socket.destroy();
  }
}

async function observe(types: (string | Frame)[]) {
  const stream = await wire();
  const events: { at: number; type: string; data: Frame }[] = [];
  frames(stream, frame => {
    if (frame.event) events.push({ at: clock(), type: frame.event, data: frame.data });
  });
  const reply = await call(stream, "events.subscribe", {
    subscriptions: types.map(type => typeof type === "string" ? { type } : type),
  });
  if (reply.type !== "subscription_started") throw Error("no subscription acknowledgment");
  return { stream, events };
}

async function cli(args: string[]) {
  const child = Bun.spawn([herdr, "--session", name, ...args], { env, cwd: root, stderr: "pipe" });
  const [out, err, status] = await Promise.all([
    new Response(child.stdout).text(),
    new Response(child.stderr).text(),
    child.exited,
  ]);
  if (status) throw Error(`Herdr CLI exit ${status}: ${err}`);
  return out.trim() ? JSON.parse(out).result : undefined;
}

const base = ["pane.created", "pane.updated", "pane.closed", "pane.moved",
  "pane.exited", "pane.agent_detected"];
const extra = ["workspace.created", "workspace.closed", "tab.created", "tab.closed"];
const control = [...base, ...extra, "pane.focused", "workspace.updated", "layout.updated"];

try {
  const readyBy = clock() + 5000;
  for (;;) {
    try {
      await request("session.snapshot");
      break;
    } catch (error) {
      if (clock() > readyBy || subprocess.exitCode !== null) throw error;
      await Bun.sleep(30);
    }
  }
  const plugin = await observe(mode === "before" ? base : [...base, ...extra]);
  const diagnostic = await observe(control);
  const initial = await request("session.snapshot");
  const panes = (snap: Frame) => snap.snapshot.panes as Frame[];
  if (panes(initial).length > 1) throw Error("fixture session was not empty");
  const anchors: { pane: string; workspace: string }[] = [];
  const created: string[] = [];
  const trials: Frame[] = [];

  for (let index = 0; index < 10; index++) {
    const kind = index < 4 ? "workspace" : index < 7 ? "tab" : "split";
    const previous = new Set(panes(await request("session.snapshot")).map(pane => pane.pane_id));
    const at = clock();
    if (kind === "workspace") await cli(["workspace", "create", "--cwd", root, "--no-focus"]);
    if (kind === "tab") await cli(["tab", "create", "--workspace", anchors[index - 4].workspace, "--cwd", root, "--no-focus"]);
    if (kind === "split") await cli(["pane", "split", anchors[index - 7].pane, "--direction", "right", "--cwd", root, "--no-focus"]);
    const replied = clock();
    const fresh = panes(await request("session.snapshot")).filter(pane => !previous.has(pane.pane_id));
    if (fresh.length !== 1) throw Error("expected exactly one new pane");
    const [pane] = fresh;
    if (kind === "workspace") anchors.push({ pane: pane.pane_id, workspace: pane.workspace_id });
    created.push(pane.pane_id);
    await Bun.sleep(250);
    const afterCreate = clock();
    const forPhase = (stream: typeof plugin, from: number, to: number) => stream.events
      .filter(event => event.at >= from && event.at < to)
      .map(event => ({ type: event.type, ms: elapsed(event.at, from) }));
    trials.push({ mode, index, kind, request_ms: elapsed(replied, at),
      plugin: forPhase(plugin, at, afterCreate),
      diagnostic: forPhase(diagnostic, at, afterCreate) });
  }
  const late = await observe(base);
  const existing = panes(await request("session.snapshot")).filter(pane => created.includes(pane.pane_id));
  if (existing.length !== created.length) throw Error("initial snapshot missed a preexisting pane");
  console.log(JSON.stringify({ mode, kind: "late-snapshot", expected: created.length,
    observed: existing.length, events: late.events.length }));
  for (const trial of trials) console.log(JSON.stringify(trial));

  const perPane = await observe(created.map(pane_id => ({ type: "pane.agent_status_changed", pane_id })));
  for (let index = 0; index < created.length; index++) {
    const pane = created[index];
    const id = crypto.randomUUID();
    const get = async () => {
      const at = clock();
      const response = await request("pane.get", { pane_id: pane });
      if (response.pane?.pane_id !== pane) throw Error("pane.get targets the wrong pane");
      return { current: response.pane.agent_session?.value === id, ms: elapsed(clock(), at) };
    };
    const prior = checkOrdering ? await get() : undefined;
    const at = clock();
    await cli(["pane", "report-agent-session", "--agent", "codex",
      "--source", "herdr:codex", "--agent-session-id", id, pane]);
    const after = prior ? await get() : undefined;
    const wanted = panes(await request("session.snapshot"))
      .find(candidate => candidate.pane_id === pane)?.agent_session;
    if (wanted?.value !== id) throw Error("snapshot lacks the reported identity");
    if (prior && after) {
      if (prior.current || !after.current) throw Error("unexpected pane.get identity");
      console.log(JSON.stringify({ mode, index, kind: "targeted-read-order", prior, after }));
    }
    await Bun.sleep(250);
    console.log(JSON.stringify({ mode, index, kind: "identity",
      plugin: plugin.events.filter(event => event.at >= at).map(event => ({ type: event.type, ms: elapsed(event.at, at) })),
      diagnostic: diagnostic.events.filter(event => event.at >= at).map(event => ({ type: event.type, ms: elapsed(event.at, at) })),
      status: perPane.events.filter(event => event.at >= at).map(event => ({ type: event.type, ms: elapsed(event.at, at) })) }));
  }
  for (let index = 0; index < created.length; index++) {
    const pane = created[index];
    const id = crypto.randomUUID();
    const at = clock();
    await cli(["pane", "report-agent", "--agent", "codex", "--state", "idle",
      "--source", "herdr:codex", "--agent-session-id", id, pane]);
    const wanted = panes(await request("session.snapshot"))
      .find(candidate => candidate.pane_id === pane)?.agent_session;
    const confirmedId = wanted?.value === id;
    await Bun.sleep(250);
    console.log(JSON.stringify({ mode, index, kind: "state-and-identity", confirmed_id: confirmedId,
      plugin: plugin.events.filter(event => event.at >= at).map(event => ({ type: event.type, ms: elapsed(event.at, at) })),
      diagnostic: diagnostic.events.filter(event => event.at >= at).map(event => ({ type: event.type, ms: elapsed(event.at, at) })),
      status: perPane.events.filter(event => event.at >= at).map(event => ({ type: event.type, ms: elapsed(event.at, at) })) }));
  }
  const tail = clock();
  await Bun.sleep(5000);
  console.log(JSON.stringify({ mode, kind: "late-events",
    plugin: plugin.events.filter(event => event.at >= tail).map(event => event.type),
    diagnostic: diagnostic.events.filter(event => event.at >= tail).map(event => event.type),
    status: perPane.events.filter(event => event.at >= tail).map(event => event.type) }));

  if (probe) {
    const cohorts = sessionStart
      ? ["quiet", "hook", "hook", "quiet", "quiet", "hook", "hook", "quiet", "quiet", "hook", "withheld"]
      : Array<string>(5).fill("quiet");
    for (const [index, cohort] of cohorts.entries()) {
      const previous = new Set(panes(await request("session.snapshot")).map(pane => pane.pane_id));
      await cli(["workspace", "create", "--cwd", root, "--no-focus"]);
      const fresh = panes(await request("session.snapshot")).filter(pane => !previous.has(pane.pane_id));
      if (fresh.length !== 1 || fresh[0].agent_session) throw Error("expected a new pane without identity");
      const pane = fresh[0].pane_id;
      const id = crypto.randomUUID();
      const test = sessionStart ? "measure_claude_start_gap" : "measure_real_herdr_identity_gap";
      const observer = Bun.spawn([probe, "--exact", "observation::" + test, "--nocapture"], {
        env: { ...env, AZAMI_HERDR_GAP_SOCKET: socketPath, AZAMI_HERDR_GAP_PANE: pane,
          AZAMI_HERDR_GAP_EXPECTED: id, AZAMI_HERDR_GAP_COHORT: cohort },
        stdout: "pipe",
        stderr: "inherit",
      });
      try {
        const reader = observer.stdout.getReader();
        let collected = "";
        const waitFor = async (marker: string) => {
          while (!collected.includes(marker)) {
            const { done, value } = await reader.read();
            if (done) throw Error("observer exited without " + marker + ": " + collected);
            collected += Buffer.from(value).toString();
          }
          return clock();
        };
        await waitFor("GAP_READY");
        if (sessionStart && cohort !== "quiet") await waitFor("GAP_CHECKING");
        // Start the hook-side read before Herdr receives the report.
        if (sessionStart) await Bun.sleep(cohort === "withheld" ? 1200 : 75);
        const at = clock();
        const publication = waitFor("GAP_OBSERVED");
        const agent = sessionStart ? "claude" : "codex";
        await cli(["pane", "report-agent-session", "--agent", agent,
          "--source", "herdr:" + agent, "--agent-session-id", id, pane]);
        const committed = clock();
        const wanted = panes(await request("session.snapshot"))
          .find(candidate => candidate.pane_id === pane)?.agent_session;
        if (wanted?.value !== id) throw Error("probe snapshot lacks the reported identity");
        const observed = await publication;
        if (await observer.exited !== 0) throw Error("plugin probe failed");
        console.log(JSON.stringify({ mode, index, kind: sessionStart ? "claude-session-start" : "plugin-silent-identity",
          ...(sessionStart ? { cohort } : {}),
          report_ms: elapsed(committed, at), observed_ms: elapsed(observed, at) }));
      } finally {
        if (observer.exitCode === null) observer.kill("SIGTERM");
        await observer.exited;
      }
    }
  }
} finally {
  for (const socket of sockets) socket.destroy();
  if (subprocess.exitCode === null) {
    subprocess.kill("SIGTERM");
    await subprocess.exited;
  }
  rmSync(root, { recursive: true, force: true });
}
