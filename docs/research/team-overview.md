# Run overview: research only

**Date:** 2026-12-14. **Researcher:** not identified in the source.

**Follow-up:** This source refers to the canceled overview proposal. The duplicate inbox copy was folded into this record.

Command names refer to the inspected revision. See the [upgrade mapping](../operations/upgrade-v0-0-3.md) for current usage.

Code inspection only: b132548 implementation under HEAD a0663b2. No runtime
measurements, service queries, builds or tests. The canceled proposal, already
committed as a0663b2, remains unchanged; this note makes no choice.

## Facts: what the current commands expose

| Command / source | Available now | Limit |
| --- | --- | --- |
| the historical Run status command — `apps/cli/src/formation.rs:503-570` | Run counts, ledger sequence and authorized Delivery/cancellation evidence. | No Member-to-Task roster or activity. |
| `pane list` — `apps/cli/src/formation.rs:1462-1476,1567-1645` | Node/pane labels, freshness and seating-readiness guidance. | Renderer omits activity; the Operator read has no selected Run seating. Member inventory explicitly omits activity/session/binding/seating (`apps/server/src/run_commands.rs:280-308`). |
| the historical report reader with a Task ID — `apps/cli/src/formation.rs:948-1056` | Paginated report kind, author, ID, sequence, time and available body; continuation token. | Requires a known Task ID. Author is not necessarily its current assignee after handover; empty/expired content is not proof of inactivity. |
| Historical multi-Task wait with explicit Run/Member selectors, `--progress` and `--after CURSOR` — `apps/cli/src/task_wait.rs:11-100,155-246` | Multiple known Tasks in one Run; optional Progress wake-up; return kind, report metadata, observed Progress and next cursor. | Stops at the first matching record; other IDs are **unconfirmed**, not necessarily pending. No roster discovery or agent activity. |

Wait defaults to Result and a 300-second timeout. Existing Results always return,
even with `--after`; remove handled IDs. `--progress` without a cursor can return
old Progress. The cursor records consumed sequences per Task for the same
Run/Member, preserving arrivals between calls. JSON has no intermediate notices;
`--progress` returns control to the agent. Progress is not completion. Canceled
work without reports can time out. Internal polling has a nominal five-second
round backoff budget excluding RPC/identity checks, not measured latency
(`apps/azami/src/main.rs:1562-1648,1664-1681`). Two Runs need separate waits.

Ordinary Members can read their assigned Tasks' reports; the coordinator/owning
Operator can read the Run's reports (`packages/application/src/authorization.rs:107-130`).
Existing creation/inbox records plus reports can maintain a caller's work list;
these four commands do not reconstruct a complete current ownership/activity map.

## Facts: server evidence and its age

Seats, current Task ownership and report metadata exist in Run replay
(`packages/application/src/run_reads.rs:136-240`; `domain/formation/src/run.rs:317-336,495-506`).
Herdr `agent_status` passes into session activity only when session identity is
available (`plugins/herdr/src/observation.rs:325-357`). The Herdr observation
fixtures exercise idle and working states (`plugins/herdr/src/observation.rs:667`).
Real provider reliability still requires a live check.

The adapter subscribes to pane events, refreshes snapshots and sends differences,
not periodic fresh activity samples (`plugins/herdr/src/observation.rs:42-134`).
The server retains activity and marks current only with observation continuity
and a live Worker connection (`apps/server/src/workers/registry.rs:438-469`).
The default Worker lease is 20 seconds, configurable (`packages/config/src/worker_deployment.rs:43-45`);
that is **not** an activity-age limit. There is no per-pane sample/receipt timestamp
or age TTL (`apps/server/src/observations.rs:111-154`). An unchanged observation can
remain arbitrarily old while continuity/heartbeats remain valid. Retained stale
values also have no displayed age; a restart loses the in-memory projection.

## Inference and missing measurements

“Idle was observed and no Result is recorded” can be an inspection cue, not proof
of stopping. False explanations include waiting for approval/input, reading or
planning, work outside that pane, an undelivered Task, delayed/failed reporting,
a replaced session or old provider evidence. Working can be unrelated work; a
Result can await review without closure. Progress may request a decision, but its
kind alone does not identify a blocker. Silence proves neither progress nor stall.

A deployment report for the 2026-12-14 investigation described combining
Herdr `agent_status` with Task reports. Earlier reports described eight Tasks across
two Teams and checks about every 30 seconds. The investigation did not measure
a script or inspect a timing log. Conditionally, eight single-page
report reads every 30 seconds means 16 reads/minute plus other reads: arithmetic,
not observed cost. Attention minutes, missed-blocker rate, reseating frequency
and frequency of silent-agent checks are unknown. Normal-work records separating
report waiting, ownership reconstruction and silence checks would establish
frequency, effort and mistaken-alert rates; none were collected here.

## Paths without a new overview, and what remains

- Documentation/help for multi-Task `wait --progress`, cursor reuse, removing
  handled IDs and separate Runs can replace repeated report reads when recipients
  report blockers. Wait cannot wake on silence or discover unknown Tasks/ownership.
- Retaining Task IDs/assignees from creation/handover and reading bodies after a
  wait returns reduces repeated inspection; bookkeeping and cross-Run waits remain.
- Small help/output wording corrections can distinguish “unconfirmed,” Result
  replay, timeout-not-stall and current-not-recent. They clarify interpretation
  without supplying activity; no change or output contract is designed here.
- Without an addition, report-driven coordination remains possible. Ownership
  and activity still require caller records, Herdr or direct questions. Wait and
  a snapshot answer different questions; whether both are needed depends on the
  unmeasured frequency and effort, not that distinction alone.
