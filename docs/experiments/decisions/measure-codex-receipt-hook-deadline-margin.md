+++
date = "2026-12-12"
area = "Worker"
title = "Measure the installed Codex Receipt hook deadline margin"
status = "On hold"
experiment = "Trace the installed prompt hook timeout, Worker acknowledgement budget, and local diagnostic write."
result = "The handler has a 900 ms Receipt budget plus up to 75 ms for the diagnostic within Codex's configured one-second timeout. Process startup adds time. End-to-end timing and interrupted-write behavior were not measured."
reason = "Measure startup through exit under a missing or unresponsive Worker before changing the hook deadline or diagnostic lifecycle."
topic = "worker"
trial_kind = "diagnosis"
revisit_when = "Measure startup through exit for the installed hook with a missing or unresponsive Worker before changing the deadline."
+++

The [installer](../../../apps/cli/src/hook_settings.rs) sets a
one-second timeout. The [hook entry point](../../../apps/azami/src/main.rs)
derives the diagnostic deadline from the
[Worker Receipt budget](../../../apps/worker/src/delivery.rs).
Writing through a temporary file makes a partial diagnostic less
likely to replace the previous record. Interruption before the file
is persisted may leave a temporary file. The latest-failure diagnostic
also has no timestamp, making its age hard to judge after recovery.
See the [diagnostic writer](../../../apps/cli/src/lib.rs) and the
[receipt hook guide](../../architecture/agent-and-shell-integration.md#delivery-receipt-hooks).

Measure process entry through exit for a healthy Worker, a missing
socket, and a Worker that accepts a connection without acknowledging
the Receipt. Check whether Codex handles the prompt, what it records
about the hook, and which diagnostic files remain. Preserve fail-open
behavior and the exclusion of prompt content and correlation tokens.
