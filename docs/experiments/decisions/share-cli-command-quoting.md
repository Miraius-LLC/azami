+++
date = "2026-12-12"
area = "CLI"
title = "Share CLI command quoting"
status = "Adopted"
experiment = "Share POSIX shell quoting among Formation recovery commands, server recovery guidance, and installed receipt hooks."
result = "The three entry points use one quoting function. Regression tests cover apostrophes, leading hyphens, control characters, and non-UTF-8 command input or paths."
reason = "Keep escaping in one place and preserve the server help fallback and the typed hook installation failure."
+++

The [MCP tools plan](../../../openspec/changes/define-mcp-tools/tasks.md)
records the work that remains for the deferred command.
