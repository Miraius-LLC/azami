# Codex 0.180.0 Windows MCP verification

> Historical fixture source at `0f062f052`: [`docs/reviews/fixtures/windows-codex-mcp`](https://github.com/Miraius-LLC/azami/tree/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/reviews/fixtures/windows-codex-mcp).

The Windows result previously reported as `unsupported call` came from the
Responses fixture. Codex 0.180.0 selects Responses Lite and Code Mode for
`gpt-6-sol`. In that mode, Codex puts declarations in a developer
`input[]` item of type `additional_tools`. The fixture read the top-level
`tools` field and returned a flat function name. The actual Code Mode entry
is the custom tool `functions.exec`, which can call the registered MCP tool.

This behavior is specified by the
[Codex 0.180.0 model catalog](https://github.com/openai/codex/blob/cc8ab2ea5654c15673ca3095fee461c88429a0c3/codex-rs/models-manager/models.json#L1052)
and the
[Responses request builder](https://github.com/openai/codex/blob/cc8ab2ea5654c15673ca3095fee461c88429a0c3/codex-rs/core/src/client.rs#L1413).

## Regression probe

Run the [probe](https://github.com/Miraius-LLC/azami/blob/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/reviews/fixtures/windows-codex-mcp/probe.ts) with Bun and the native
Codex 0.180.0 on PATH. It starts a local Responses endpoint and a synthetic
stdio MCP server. The printed disposable profile can be removed after the run.

```sh
bun docs/reviews/fixtures/windows-codex-mcp/probe.ts --legacy-fixture
bun docs/reviews/fixtures/windows-codex-mcp/probe.ts
```

| Case | Windows 11 x64 | macOS arm64 |
| --- | --- | --- |
| Legacy fixture reads top-level tools and returns a flat call | Exit 1. MCP status listed `task_list`, and Codex returned `unsupported call`. | Exit 1. Same output. |
| Fixture reads `additional_tools` and returns `functions.exec` | Exit 0. The actual MCP server's text reached the next Responses request. | Exit 0. Same output. |
| Switch the original probe to `gpt-5.4` with the same MCP command and path | The top-level catalog included `mcp__azami_member.task_list`. | Same catalog placement. |

The Windows probe emitted a helper-alias warning because its disposable
Codex profile was under the operating system's temporary directory. The
corrected probe succeeded in that same location.

## Real Windows owned window

A separate Windows 11 x64 interactive logon trial used native Herdr 0.9.5,
native Codex 0.180.0, and matching Azami Windows and macOS binaries
(`14575e7e58ac5c1770231dbe33cb3657f2e4ba50`). The Server used a disposable
SQLite Ledger and private HTTPS origin. The Windows Worker used real approval
and a fresh credential. The coordinator created one Task for the Windows seat.
All model traffic went to the local Responses fixture.

| Scene | Result | Evidence file |
| --- | --- | --- |
| Legacy mock response in the seated Codex window | Codex returned `unsupported call` while the request contained `functions.exec` in `additional_tools`. | `window-model.log` |
| Corrected response in the same window | `task_list` returned the existing Task ID, summary and acceptance criterion through the real Windows Azami MCP. | `live-task.json`, `window-model.log` |
| Result and coordinator history | `task_result` returned a Report ID. The coordinator read exactly one Report with that ID, the original Task ID, and the fixture body. | `window-model.log`, `live-history.json` |

The isolated Codex test profile pre-approved its Azami MCP tools. This run
qualified the tool route with a local model fixture. Interactive approval,
external model sessions, and automatic Message delivery were outside its scope.
No Azami product changes were needed for this finding.
