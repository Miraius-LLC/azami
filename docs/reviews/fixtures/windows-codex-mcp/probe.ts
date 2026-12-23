import assert from "node:assert/strict";
import { mkdtemp, mkdir, realpath, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { Readable } from "node:stream";

const marker = "fixture task listed";

async function runMcp() {
  const methods = {
    initialize: {
      protocolVersion: "2025-11-25",
      capabilities: { tools: {} },
      serverInfo: { name: "fixture", version: "1" },
    },
    ping: {},
    "tools/list": {
      tools: [{
        name: "task_list",
        description: "List fixture tasks",
        inputSchema: { type: "object", properties: {}, additionalProperties: false },
      }],
    },
    "tools/call": { content: [{ type: "text", text: marker }] },
  };

  for await (const line of createInterface({ input: process.stdin })) {
    const request = JSON.parse(line);
    if (request.id === undefined) continue;
    const result = methods[request.method as keyof typeof methods];
    const reply = result
      ? { result }
      : { error: { code: -32601, message: "Unknown method" } };
    console.log(JSON.stringify({ jsonrpc: "2.0", id: request.id, ...reply }));
  }
}

type Tool = { name: string; tools?: Tool[] };

async function runProbe(legacyFixture: boolean) {
  const codex = Bun.which("codex");
  assert(codex, "A native Codex 0.180.0 must be on PATH");
  const root = await realpath(await mkdtemp(join(tmpdir(), "azami-codex-mcp-")));
  console.log(JSON.stringify({ fixtureDirectory: root }));
  let advertisedExec = false;
  let observedResult = false;
  let calls = 0;
  const server = Bun.serve({
    hostname: "127.0.0.1",
    port: 0,
    async fetch(request) {
      const path = new URL(request.url).pathname;
      if (request.method === "GET" && path === "/v1/models") {
        return Response.json({ models: [], data: [] });
      }
      if (request.method !== "POST" || path !== "/v1/responses") {
        return new Response(null, { status: 404 });
      }
      const body = await request.json();
      const input = body.input ?? [];
      const additionalTools: Tool[] = input
        .filter((item: { type: string }) => item.type === "additional_tools")
        .flatMap((item: { tools?: Tool[] }) => item.tools ?? []);
      const tools: Tool[] = legacyFixture
        ? body.tools ?? []
        : [...(body.tools ?? []), ...additionalTools];
      advertisedExec ||= tools.some((tool) =>
        tool.name === "functions" && tool.tools?.some((entry) => entry.name === "exec")
      );
      const output = input.findLast((item: { type: string }) =>
        item.type === "custom_tool_call_output" || item.type === "function_call_output"
      )?.output;
      observedResult ||= JSON.stringify(output ?? "").includes(marker);
      console.log(JSON.stringify({
        topLevelTools: (body.tools ?? []).length,
        additionalTools: additionalTools.map((tool) => tool.name),
        advertisedExec,
        output,
      }));

      // Each run asks the real App Server to dispatch exactly one tool call.
      const id = crypto.randomUUID();
      const response = { id, object: "response", model: "gpt-6-sol", output: [] };
      const call = advertisedExec
        ? {
          type: "custom_tool_call", namespace: "functions", name: "exec", call_id: id,
          input: "text((await tools.mcp__azami_member__task_list({})).content[0].text);",
        }
        : { type: "function_call", name: "mcp__azami_member__task_list", call_id: id, arguments: "{}" };
      const item = calls++ === 0 ? call : {
        type: "message", role: "assistant", id,
        content: [{ type: "output_text", text: "Fixture complete." }],
      };
      const events = [
        { type: "response.created", response },
        { type: "response.output_item.done", item },
        {
          type: "response.completed",
          response: { ...response, status: "completed", usage: { input_tokens: 1, output_tokens: 2, total_tokens: 3 } },
        },
      ];
      return new Response(events.map((event) =>
        `event: ${event.type}\ndata: ${JSON.stringify(event)}\n\n`
      ).join(""), { headers: { "content-type": "text/event-stream" } });
    },
  });

  try {
    const home = join(root, "codex");
    await mkdir(home);
    await writeFile(join(home, "config.toml"), `
model = "gpt-6-sol"
model_provider = "fixture"
cli_auth_credentials_store = "file"
approval_policy = "never"
web_search = "disabled"
check_for_update_on_startup = false
[analytics]
enabled = false
[features]
daemon_updates = false
responses_websockets = false
[model_providers.fixture]
name = "Local fixture"
base_url = "http://127.0.0.1:${server.port}/v1"
wire_api = "responses"
supports_websockets = false
`);
    await writeFile(join(home, "auth.json"), '{"OPENAI_API_KEY":"local-fixture"}');
    const args = JSON.stringify([import.meta.path, "--mcp"]);
    // Only the synthetic in-process fixture's tool is pre-approved.
    const mcp = `mcp_servers.azami_member={command=${JSON.stringify(process.execPath)},args=${args},required=true,default_tools_approval_mode="approve"}`;
    const env = Object.fromEntries(Object.entries(process.env).filter(([key]) =>
      !/^(CODEX_|OPENAI_|AZAMI_|HERDR_)/i.test(key)
    ));
    Object.assign(env, { CODEX_HOME: home, OPENAI_API_KEY: "local-fixture", NO_PROXY: "127.0.0.1,localhost" });
    const child = Bun.spawn([codex, "app-server", "--listen", "stdio://", "-c", mcp], {
      cwd: root, env, stdin: "pipe", stdout: "pipe", stderr: "inherit",
    });
    const rows = createInterface({ input: Readable.fromWeb(child.stdout) })[Symbol.asyncIterator]();
    const deadline = setTimeout(() => {
      console.error("App Server fixture deadline expired");
      child.kill();
    }, 30_000);

    function send(frame: object) {
      child.stdin.write(JSON.stringify(frame) + "\n");
      child.stdin.flush();
    }

    async function read() {
      const row = await rows.next();
      assert(!row.done, "App Server closed its output");
      return JSON.parse(row.value);
    }

    async function rpc(id: number, method: string, params: object) {
      send({ id, method, params });
      for (;;) {
        const message = await read();
        if (message.id !== id) continue;
        assert(!message.error, JSON.stringify(message.error));
        return message.result;
      }
    }

    try {
      await rpc(1, "initialize", { clientInfo: { name: "azami", version: "0.0.3-dev" } });
      send({ method: "initialized" });
      const { thread } = await rpc(2, "thread/start", {});
      const status = await rpc(3, "mcpServerStatus/list", {
        threadId: thread.id, serverName: "azami_member", detail: "toolsAndAuthOnly",
      });
      const mcpServer = status.data.find((entry: { name: string }) => entry.name === "azami_member");
      assert.deepEqual(Object.keys(mcpServer?.tools ?? {}), ["task_list"]);
      await rpc(4, "turn/start", { threadId: thread.id, input: [{ type: "text", text: "List the fixture tasks." }] });
      for (;;) {
        const message = await read();
        if (message.method !== "turn/completed") continue;
        assert.equal(message.params.turn.status, "completed");
        break;
      }
      assert(advertisedExec && observedResult, "expected the advertised Code Mode exec route to return the MCP fixture result");
    } finally {
      child.stdin.end();
      await child.exited;
      clearTimeout(deadline);
    }
  } finally {
    server.stop(true);
  }
}

if (process.argv.includes("--mcp")) {
  await runMcp();
} else {
  await runProbe(process.argv.includes("--legacy-fixture"));
}
