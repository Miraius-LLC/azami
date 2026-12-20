# 0019 — Replace managed Workers in place

**Status** Proposed.

## Context

A managed macOS or Linux Worker has a host process that preserves the
local Receipt listener and a child that delivers to provider windows.
In an isolated Linux fixture, the equivalent single Worker used 14.33
MiB PSS instead of 31.35 MiB, but stopping it for an update lost all six
new Receipts in the gap. A [separate Unix prototype](../experiments/worker/in-place-worker-exec.md)
preserved the listening socket and its lock across a same-PID exec and
acknowledged queued hooks through short pauses. Its candidate crash
still lost the pending Receipts.

## Decision

Use one process per owned managed Worker. Verify a pinned candidate
using read-only preflight, close the old input admission boundary,
finish accepted Receipt intake, and exec without closing the listener
or releasing its lock. Reopen the same durable spool and use fresh
Server and window observations before input resumes. The process PID
does not confer delivery authority. Use the established direct
delivery reconciliation for any uncertain input.

Retain the previous image until the replacement is ready. A candidate
that detects an early startup failure can exec the verified return
image once with the same descriptors. Report an abrupt exit or a
start-up hang explicitly using the existing OS service and status
boundary. Keep the stopped service's activation evidence and the last
verified return image. Do not add a receiver or supervisor for crash
recovery.

A running legacy host remains active when install explains the planned
one-time stop/start. The existing registration then starts the
single-process image. Deliver single-process startup and in-place
replacement as separate implementation stages and deploy them together.
Windows continues to use its foreground Worker.

## Alternatives

- Keep the two-process host. It accepts Receipts through a child crash
  and avoids a planned conversion, at the cost of an extra resident process,
  a second runtime and duplicated observation work.
- Stop and start a single Worker at every update. This loses new
  Receipts while no process has the listener, including in the measured
  subsecond hook failure path.
- Ask the OS manager to keep the socket or restart the process. These
  mechanisms can restore a listening endpoint or a configured program,
  but selecting the last Ready image and durably acknowledging a hook
  still need application ownership. An extra crash-time receiver is
  outside this decision.

## Consequences

A cooperative update must preserve valid Receipt intake throughout and
must not mistake missing Receipt evidence for unsent input. An
uncooperative crash can temporarily interrupt acceptance. The proposed
memory benefit and source deletion must be verified on the actual
Worker while preserving delivery latency and recovery.

The [replacement design](../../openspec/changes/replace-worker-in-place/design.md)
owns the update sequence, activation status, compatibility window and
acceptance tests.
