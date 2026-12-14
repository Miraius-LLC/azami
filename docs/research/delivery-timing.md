# Codex Delivery timing research

**Date:** 2026-12-14. **Researcher:** member-9.

**Follow-up:** The need review called for a controlled stage-timing experiment before deciding whether to ship instrumentation. This source adds no timing samples.

Source review at `fc1c309`. No new timing samples. The coordinator reported
4–10 s from creating work to the conversation starting, and waits of several
minutes when the destination was already working. Sample count, session state
during the 4–10 s observations, and exact start/end markers were not provided.
This is an observed operational symptom. Its frequency across Deliveries is unknown.

## Stages and available evidence

| Stage | What the current checkout records and what remains missing |
| --- | --- |
| CLI request → Server Task transaction → offer dispatch | The Server samples wall time before writing, commits Task, Delivery and initial reservation, then dispatches through the Worker stream before returning the create response. The initial registration and reservation share the Task timestamp. Ledger sequence orders the facts, but gives no independent commit or send time. A caller can time CLI return independently. `apps/server/src/run_commands.rs:462–507`, `packages/storage/src/ledger.rs:2422–2429,2525–2545`, `apps/server/src/workers/registry.rs:357–391`. |
| Worker receive → session verification → input admission | The Worker receives the offer, observes Herdr sessions and selects the queue for the bound Codex thread. It binds session/token evidence and awaits admission before submission. Bind has Server wall time, admission has database wall time. They provide durable checkpoints. Offer decode/handler entry, snapshot duration, executable lookup and RPC round trips have no per-Delivery success timings in this path. Deferral diagnostics identify some failures. `apps/worker/src/connection.rs:524–554`, `apps/worker/src/delivery.rs:635,837–865,920–926,1000–1026`, `apps/server/src/workers.rs:834–854`, `packages/storage/src/ledger.rs:1156–1198`. |
| Native queue → Codex session → prompt hook | Worker spawns `codex queue` once for the verified thread and waits under the deadline. Output is discarded and the child wait result is ignored, yielding uncertain submission. There is no saved queue start/exit, enqueue acknowledgement, dequeue time, or prior-turn end. An exit observed in a future trial still needs its meaning verified against the pinned Codex version. Codex documents `UserPromptSubmit` as an active-turn hook for a prompt about to be sent. A matching hook evidences that boundary. First visible prompt and first model output are separate endpoints. `apps/worker/src/delivery.rs:1247–1271`, `apps/cli/src/lib.rs:914`. [Codex hooks reference](https://learn.chatgpt.com/docs/hooks#userpromptsubmit) |
| Hook → Worker local save → Server Receipt | Hook parses stdin and forwards over the local socket. Worker checks the evidence, saves it locally under the persistent path and forwards, including retries. AgentHook `turn_started` is constructed without `source_at`. Server stamps `occurred_at` before the Receipt write. Thus the Receipt displayed in status/inbox has a Server-side timestamp, with no hook launch, local acknowledgement, or durable commit-return timestamp. Failure logs can flag missing acknowledgement or rejection. `apps/azami/src/main.rs:81–115,1147–1157`, `apps/worker/src/delivery.rs:3759–3817`, `apps/worker/src/connection.rs:766–814,831–913`, `apps/server/src/workers.rs:1148–1184`, `apps/cli/src/formation.rs:245–277,713–718,1350–1362`. |

Historical evidence at a different revision gives Codex bind-to-Receipt medians
of 1,984 ms (PostgreSQL) and 2,184 ms (SQLite), with much larger A/A spread.
Prior create-to-first-Receipt observation also included polling. Neither supplies
the current stage split. See `docs/experiments/decisions/defer-codex-delivery-stage-measurement.md:22`
and `docs/experiments/formation/cross-machine-delivery-latency.md:444–464`.

## Hypotheses and options

Busy-session backlog is consistent with the reported minutes. Queue submission,
Codex scheduling and hook/Receipt delay can all contribute to the reported
seconds. Existing records can bracket a coarse bind/admission-to-Receipt span
in an authorized ledger extract, with clock-offset caveats. They cannot divide
either reported wait retrospectively. Queue progress without a Receipt and a
delayed or missing hook can look alike. Without further measurement, that
ambiguity remains and tuning a particular stage would be speculative. A
documentation-only option is to explain the evidence and use existing
historical Run status JSON and historical inbox JSON with the selected Run
and Member where applicable, looking up the same Delivery ID and its Receipt.
A controlled caller can also time the existing create command and first
observed Receipt as an upper bound for Receipt visibility, with polling delay.
These options involve no new command or recurring user setup and give no
per-stage attribution.

## Proposed measurement, not run

Preregister under the existing Delivery timing record per
`docs/experiments/README.md:43–140`. Use a disposable authorized Server, Worker,
Herdr and authenticated Codex session, synthetic fixed Task and exact
`azami task create` invocation for the pinned revision. Pin commits, binary
and fixture digests, OS/CPU, Codex/Herdr versions, hook trust/configuration,
DB/network placement, warm-up, limits and load. Pair warm idle samples
separately from a controlled busy cohort with a logged prior-turn end and
fixed remaining busy interval. Keep question/approval waits separate if
included. Record exact client start/return, server request/commit/stream send,
Worker decode/observe/bind/admit, queue spawn/exit, prior-turn end, matching
prompt/hook start and end, local save, forward and Receipt commit return.
Use monotonic intervals within each clock domain, a common observer or
calibrated clock offset with uncertainty across hosts, and per-sample synthetic
correlation. If actual enqueue/dequeue cannot be observed, label spawn/exit
to hook as a proxy span and preserve overlap. Measure visible start separately
if matching the operator's observation.

Example plan for review: two warm-ups and 20 baseline A/A pairs per cohort,
then 20 alternating marker-off/on pairs to bound probe overhead, one pair at
a time. Preregister bounded idle/busy deadlines, stop on duplicate input or
mismatched Receipt, and preserve failures, timeouts, interrupted and missing
markers. Preserve one input and one matching Receipt and equivalent outcomes.
Report attempted/completed counts, ms p50/p95/p99, A/A spread and descriptive
tails. Apply the existing 250 ms offer-to-adapter and 2 s dispatch-to-evidenced
turn-start p95 targets only to the matching warm idle boundaries
(`openspec/changes/measure-formation-workflow/tasks.md:50–57`). Record conditions,
raw sanitized event journal and SHA-256, outcome/decision and revisit criteria,
generated index and fixture cleanup. Keep private prompts, tokens, paths and
session identities out of shared artifacts.
