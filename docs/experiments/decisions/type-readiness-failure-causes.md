+++
date = "2026-12-10"
area = "Server"
title = "Type readiness probe failure causes"
status = "Adopted"
experiment = "Keep the cause of probe setup, transport, and response failures typed inside the server. Preserve the public CLI diagnostics, logs, and exit codes."
result = "Readiness failures retain the client setup or transport cause, or the unexpected HTTP status. Regression tests cover each cause and its log text. CLI smoke tests cover the existing reports and exit codes."
reason = "The server can distinguish probe failures while the CLI uses a single public classification for those failures."
+++

Implemented in `2290863ce97664211eb417cf2d965f296aaff220`.

The [MCP tools plan](../../../openspec/changes/define-mcp-tools/tasks.md)
records the work that remains for the deferred command.
