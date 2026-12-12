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
anchor = "trial-record"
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

## Trial record

| Method and outcome | Target | Baseline and candidate | Machine conditions | Result and sampling | Reason | Machine dependence | Original evidence (SHA-256) | Revisit conditions |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Static diagnosis of the installed Codex Receipt hook; **On hold**. | At `cdd343fc`: `apps/cli/src/hook_settings.rs:238`, `apps/azami/src/main.rs:59,99`, and `apps/worker/src/delivery.rs:2571`. | Baseline `cdd343fc`; no timing candidate was built. | No machine conditions recorded for a timing run. | Configured values: 900 ms for Receipt forwarding and up to 75 ms for the diagnostic, within the 1000 ms Codex timeout. Process startup consumes time outside the handler budget. Startup-to-exit duration, A/A, and A/B: Not measured. | The configured budgets leave at most 25 ms for startup and any work beyond the diagnostic deadline in the worst case. The code inspection cannot establish that the running hook stays inside one second. | Undetermined. Process startup and filesystem latency can vary by host. | Historical code review, not a measurement log: `85f66823cfcac19beecb4a0c2f276b9537c9f0f8aeacc94125f5a31e34ec4aee`. No timing original was produced. | Use the installed `UserPromptSubmit` hook with the same synthetic Delivery frame for a healthy Worker, a missing socket, and a connection that never acknowledges. Measure hook launch to exit and preserve fail-open input and diagnostic redaction. The configured 1000 ms timeout is the limit to check. Preregister the pair count and minimum margin before testing a change. |

See [Raw records and cleanup](../README.md#raw-records-and-cleanup) for access to restricted evidence.
