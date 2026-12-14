# Deferred Delivery investigation

**Date:** 2026-12-14. **Researcher:** member-10.

**Follow-up:** The need review called for safe automatic recovery of eligible deferred deliveries. It was subsequently implemented.

Command names refer to the inspected revision. See the [upgrade mapping](../operations/upgrade-v0-0-3.md) for current usage.

## Observed facts and scope

Read-only investigation on 2026-12-14; no implementation, service/configuration changes, commit, or push. Worktree HEAD `d51f9397160c40b48382df7a0039f88780d0f850` equals locally fetched `origin/develop` (0/0), initially clean. Installed `azami --version` reports `0.0.3-dev`, clean source `f20efbb0ad8a1bd0f9d9a494efb706fa1ab2ecf7`; the intervening diff changes service-status code/docs/localization, not the Delivery paths below. Executed inbox and CLI help reads; no delivery reproduction, runtime tests, or workspace check. The reported incident and `docs/reviews/worker-service-path.md:27` are prior evidence, not a new measured failure. No incidence denominator is available.

## (1) Reasons and evidence of recovery

The complete domain enum is at `domain/formation/src/run.rs:83`. The following recovery clues are diagnostic implications of the checks, **not proof that the old Delivery will resume**.

| Stored reason | Trigger and source | Recovery clue to inspect |
| --- | --- | --- |
| `worker_unavailable` | No live connection/offer capability/stream capacity; also unsuitable replacement generation (`apps/server/src/workers/registry.rs:274`). | Live subscribed Worker with required capabilities and available stream; local `azami worker status --json` alone does not prove server-side readiness. |
| `binding_changed` | Current pane/session binding absent or changed; Worker independently checks the offered identity (`apps/server/src/workers/registry.rs:313`, `apps/worker/src/delivery.rs:825`). | `azami pane list --json` and the seated destination agree on Node, pane, session and current binding; a replacement session is not the old destination. |
| `no_eligible_native_route` | Missing input capability, unsupported runtime, invalid historical frame ID, or no verified native endpoint, including Codex resolver/PATH problems (`apps/server/src/workers/registry.rs:295`, `apps/worker/src/delivery.rs:810`, `:834`, `:847`). | Worker diagnostics show the intended runtime/endpoint is available in the Worker's environment; pane visibility or shell PATH alone is insufficient. Invalid stored IDs cannot be repaired by reconnecting. |
| `worker_at_capacity` | Excess offers while the Worker processes a handoff and holds its next offer (`apps/worker/src/connection.rs:985`, `apps/worker/src/delivery.rs:121`). | Current handoff/held offer finishes and capacity becomes available; this is not an automatic retry signal. |
| `observation_unavailable` | Server projection not current, or Worker session/socket observation fails or exceeds budget (`apps/server/src/workers/registry.rs:310`, `apps/worker/src/delivery.rs:816`, `:898`). | Fresh matching observation succeeds; inspect Worker diagnostics and pane listing. |
| `payload_too_large` | Rendered Codex queue argument exceeds the limit, including header/frame, before admission (`apps/worker/src/delivery.rs:525`, `:913`). | A shorter future message fits the complete argument budget; restarting cannot shrink the existing payload. |

`no_eligible_native_route` also represents proven non-submission after admission: details distinguish `deadline_expired`, `session_mismatch`, `rejected_before_input`, and `unavailable` (`domain/formation/src/run.rs:967`; display at `apps/cli/src/formation.rs:355`). Inspect those details and the corresponding deadline/session/endpoint condition, not only the broad reason.

## (2) Why reconnect does not redeliver

`delivery_reoffer_target` requires a fenced old generation, an open Task, unchanged Task generation and seat binding, and no input admission, deferral, abandonment, or Receipt (`domain/formation/src/run.rs:795`). Repeating the original create command uses the same filter (`packages/storage/src/ledger.rs:2653`). Deferral also prevents subsequent admission (`domain/formation/src/run.rs:943`). This exclusion is explicit policy, not merely an omitted reconnect branch: ADR 0004 lines 53–61 and the “Recover an offer after replacing the server” scenario in `openspec/changes/add-message-delivery/specs/message-delivery/spec.md` state it. The sources establish intentional exclusion; they do not establish why every proven non-submission must remain permanently excluded. An interrupted reserved offer with no outcome is different: losing the connection before dispatch leaves it pending (`apps/server/src/workers/registry.rs:355`).

## (3) Duplicate-input risk

A missing Receipt is not evidence of non-submission. Queue insertion/socket writing may succeed before a response or hook arrives. The specification's “Reconcile without repeating agent input” requirement forbids treating that uncertainty as permission to send again. The domain admits input once and fences it to the offer generation/session (`domain/formation/src/run.rs:929`); ordinary deferral rejects existing input/Receipts (`:887`), while post-admission deferral requires proven non-submission (`:967`). Clearing only the reoffer deferral check would not supply a complete retry contract. Cancelling/recreating changes identity and does not itself establish that no earlier input reached an agent. Unknown input is a separate state that blocks affected changes (`:907`); abandonment is not proof of non-submission.

## (4) Current coordinator workflow and non-feature alternatives

Inspect the historical coordinator-scoped status JSON for `deferred_deliveries` and `latest_delivery_deferral`, then the historical coordinator inbox JSON for durable notices (`apps/cli/src/formation.rs:523`, `:1171`). Status is a count/latest summary, not a complete per-Delivery list. Notices include Task/Delivery IDs, reason and optional non-submission details; only some reasons currently supply next commands (`:343`). `azami pane list --json` and Worker diagnostics help distinguish the cases above. Help was executed for status, task, cancel, pane list and worker status; task exposes create/close/cancel/reports/wait, with no retry subcommand.

After the cause is repaired, a Member can read the original Task through inbox and report against it: report acceptance requires the current assignee and an open Task, not a Delivery Receipt (`domain/formation/src/run.rs:1177`; inbox guidance also at `locales/en.ftl:129`). This requires the Member to be prompted or already polling; it does not wake a silent session. If a new native handoff is needed, the available cancel/create workflow uses a new Task/command identity and fragments history. Check the prior outcome and coordinate with the recipient first; uncertain input needs its existing reconciliation procedure rather than assuming a deferral.

Documentation/help could explain that “deferred” is not a retry queue, show the six diagnostic paths, distinguish pending/unknown/deferred, and describe inbox-based continuation. A small change to existing status/inbox guidance could expose these next steps consistently without adding a retry operation. These are alternatives for review, not a chosen design.

## Inferences and unknowns

Transient connection/observation failures, service PATH mistakes and bursts can strand otherwise usable Tasks; payload/identity failures may persist until their specific cause changes. Frequency is unknown: one reported incident and code paths do not measure prevalence. With no new retry feature, silent recipients need manual prompting/inbox polling or cancel/create for a fresh handoff; active recipients can retain the original Task. Real recovery success, repeated-input incidence and cross-machine frequency were not measured. No recommendation is made.
