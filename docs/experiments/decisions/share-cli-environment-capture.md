+++
date = "2026-12-10"
area = "CLI"
title = "Share CLI environment capture"
status = "Adopted"
experiment = "Reuse the environment capture in the CLI assembly. Preserve each caller's config precedence, error mapping, and read order."
result = "Commit `0517dd3` shares environment capture across Operator, Member, and Worker setup. Regression tests cover read order and local configuration failure diagnostics. Performance: not measured."
reason = "Use one capture path while preserving each caller's configuration precedence, failure mapping, and read order."
+++

The [MCP tools plan](../../../openspec/changes/define-mcp-tools/tasks.md)
records the work that remains for the deferred command.
