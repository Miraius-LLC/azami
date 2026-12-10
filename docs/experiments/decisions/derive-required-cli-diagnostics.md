+++
date = "2026-12-10"
area = "Checks"
title = "Derive required CLI diagnostic keys"
status = "Adopted"
experiment = "The CLI chooses diagnostic keys while the catalog check keeps a separate required list. Derive the required keys from the failure classification and test missing entries."
result = "The CLI tests derive required keys and variables from diagnostic selection. Deleting a required entry from both catalogs fails validation. Readiness, report input, and Worker credential diagnostics retain their English and Japanese terminal text, canonical JSON, and exit codes."
reason = "The CLI owns diagnostic selection, the client owns the recognized Run rejection codes, and the shared catalog check validates translations against those contracts."
+++

The [MCP tools plan](../../../openspec/changes/define-mcp-tools/tasks.md)
records the work that remains for the deferred command.
