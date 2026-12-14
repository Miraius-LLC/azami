# Design

## Context

See [proposal.md](proposal.md) for the problem and scope. Inspected at `d51f939`; the installed CLI was `0.0.3-dev` at `f20efbb0`, with no intervening changes to the cited paths. The earlier research is intentionally uncommitted; this design carries its own source evidence.

**Observed in code:** cancellation appends a single transition (`packages/application/src/run_commands.rs:512`, `packages/storage/src/ledger.rs:642`), closes the Task and refuses unresolved input (`domain/formation/src/run.rs:698`). Delivery registration, reoffer, and admission require open work (`:726`, `:795`, `:929`). Inbox builds a cancellation entry (`packages/application/src/run_reads.rs:487`). The Worker uses Codex queue or Claude socket, and queue completion alone yields an uncertain outcome (`apps/worker/src/delivery.rs:1166`, `:1184`). Wire Delivery already carries a Message, Task association and expected session (`packages/protocol/proto/azami/v1/formation.proto`, `Delivery` and `Message`).

**Unverified:** when those runtimes expose queued input during a question, permission dialog, or active tool call. Two blocked Members are a reported incident, not a reproduced provider trial. The proposed behavior below is not implemented or measured.

## Goals / Non-Goals

**Goals:** make cancellation awareness part of the existing cancel operation, reuse Message/Delivery infrastructure, and let agents distinguish obsolete work from authorized replacement work.

**Non-Goals:** a general messaging command, forced runtime interruption, rollback, a new acknowledgement workflow, autonomous replacement Tasks, automatic permission acceptance, or guaranteed immediate visibility in every provider state. No host route implementation is included.

## Decisions

### 1. Commit cancellation and its notice atomically

Extend the existing storage cancellation transaction to append the original cancellation Event and a versioned cancellation-notice registration Event. Allocate stable Message and Delivery IDs under the cancellation command identity; return those original IDs on a matching retry. Register exactly one notice for the Task's current assignee, regardless of whether its work Receipt has arrived: the assignee may have read inbox manually. A retry with a different command ID against closed work stays rejected.

The registration stores the cancellation event reference, Task ID and generation, recipient, captured seat binding (when present), and notice identity. The cancellation reason remains in the existing cancellation event; compose notice content deterministically from those facts rather than persisting a second independent reason. Use the existing Message wire envelope and `azami-message` handoff interface, not a second delivery service. Commit failure writes neither fact. Worker unavailability does not prevent cancellation; it leaves durable pending/deferral evidence. Dispatch happens only after commit and survives server restart without requiring the user to repeat cancel.

Alternative: dispatch before recording cancellation risks warning about a cancellation that failed. A separate best-effort send after commit can lose the notice on a crash. A replacement Task would misrepresent a notification as work and solicit an invalid Report.

### 2. Make purpose explicit instead of weakening closed-Task checks

Introduce a domain Delivery purpose with work and task-cancellation variants. Historical registrations always mean work. A new cancellation registration is valid only with the causal cancellation committed in the same transaction, matching Task generation and assignee. Callers cannot obtain this exception by setting a wire field or writing arbitrary text.

Use one purpose-aware eligibility function for registration, offer/reservation, reoffer, binding, and input admission. Work retains today's open-Task requirement. A cancellation notice requires its original cancellation fact, an active Run, and the captured Member/binding still current; it does not require reopening the Task. All other invariants remain: Worker authority, Node and session identity, binding revision, offer generation, single admission, token digest persistence, native identity checks, and typed deferrals. Reports still require open work.

Freeze the current assignee's binding at cancellation, not the coordinator's pane or whichever session later occupies the Role. If there is no binding, record a no-destination deferral with the notice intent and never auto-retarget. If the binding changes later, defer through the existing binding-changed path. Do not send to historical assignees: handover already changes work authority. This deliberately prioritizes correct conversation identity over eventual delivery to a different session.

Alternative: removing `open_task` globally would allow stale work to be injected after cancellation. Sending directly from the CLI would bypass durable admission and reconciliation.

### 3. Reuse submission, reconciliation and evidence

Carry explicit purpose and cancellation context in an additive Worker protocol extension. Dispatch notices only to Workers advertising support; an older Worker yields an inspectable unsupported-capability deferral and must never render the notice with the ordinary work header. The server owns eligibility; the Worker owns rendering and native I/O.

Prefer verified Codex queue and Claude socket exactly as for work. Keep one selected adapter per admitted attempt. Unknown submission is not non-submission: no automatic resend, route switch, or fallback after it. A guarded Herdr route is eligible only after its separately reviewed implementation exists and native routes are proven ineligible before admission; no raw typing or interrupt keys are introduced here.

A canceled Task can now own an unresolved *notice* admission. Apply the existing lease, reconciliation, abandonment, seating and Run-end fences to it. Cancellation remains committed while notice input is uncertain. If the Run ends before admission, do not dispatch new input; derive a visible terminal Run-ended/not-sent state from the end Event and retained notice. Run end need not wait for never-admitted notices. Already admitted uncertain input still blocks Run end until existing resolution or explicit abandonment permits it; matching late Receipts retain `after_run_end` semantics. This bounds stale notices without changing Run termination authority.

Reconnect recovers the same notice ID under the existing fenced-offer rules, with purpose-aware eligibility replacing only the work-open predicate. No automatic backfill or resend is introduced for historical cancellations or definitively deferred notices. Preserve supporting observations, `received`, and hook-proven `turn_started` independently. None proves cessation of prior work or its side effects.

### 4. Render one unambiguous notice and reuse reads

Render a cancellation-specific header with Run, Member, Task, verbatim recorded reason, and the existing inbox command. Say that no further work or Report is requested for the canceled Task, and that current authorized replacement work is unaffected. Omit the ordinary result-report command. Preserve the trailing frame and existing language policy; never interpret reason text as control metadata.

Cancel returns committed cancellation plus Message/Delivery identity and dispatch evidence, without waiting for agent acceptance. Inbox/status associate every pending state, deferral and Receipt with purpose and Delivery ID; sequence later notice facts so a cursor after cancellation can find them. Keep current visibility checks and preserve prior work Receipts. Document that “canceled,” “notice accepted,” and “work stopped” are different statements; do not invent a stopped field. A late Report keeps its current error classification and points to an inbox command built from the already verified Run/Member, without credential lookup or automatic retry.

Alternative: help alone cannot reach an agent already waiting. Extra polling commands or acknowledgement commands add user steps without establishing tool cessation.

### 5. Preserve persisted and wire compatibility explicitly

Keep old cancellation and work-registration payload meanings unchanged. Introduce a new versioned registration kind and gate writes through the existing ledger reader registry; gate the whole cancellation transaction if that kind is unavailable. Add any new deferral representation under the same compatibility rules. Replay of old history does not fabricate notices. An additive schema change, if needed, must declare policy in `packages/storage/src/compatibility.rs`; migration numbering and event versions stay independent.

Regenerate and commit protocol bindings with future source edits. Missing wire purpose on historical/ordinary traffic means work; unknown purpose must never authorize input. Worker capability negotiation prevents old Workers ignoring a new field and treating cancellation as work. Domain owns eligibility, storage owns atomic persistence/compatibility, application owns authorization and reads, server owns dispatch, Worker owns native routing, and CLI owns presentation. No new architectural service is introduced; update ADR 0004's Delivery contract during implementation to record this lasting eligibility distinction.

## Risks / Trade-offs

- **Question or approval waits may hold native input indefinitely** → run the disposable acceptance matrix in tasks before claiming support; keep pending evidence truthful. If a target state cannot expose input without intervention, report that limitation and return the design for review instead of adding interruption implicitly.
- **Notice becomes stale after a new Task starts** → name only the canceled Task; never instruct a blanket stop or discard replacement work.
- **Cancellation races with Report, admission, reseating, or Run end** → serialize through storage and test both orders; retain all old evidence and current authority checks.
- **Recipient/session changes reduce delivery coverage** → retain visible deferral; do not silently send potentially sensitive reason text elsewhere.
- **Additional notice admission can delay Run end** → reuse existing abandonment after lease/grace; explain the notice Delivery ID, without re-opening or re-canceling work.
- **Native handoff does not prove semantic attention** → no stop guarantee, no Receipt-based completion inference, and no duplicate send in response to silence.

## Migration Plan

Ship readers and additive protocol support first; activate new registration only when live ledger readers permit it. Validate mixed-worker behavior before rollout. A downgrade after new events exist must use a reader that understands those events; do not erase new rows or lower compatibility assertions. Historical cancellations remain pull-only. Validate stored pre-change history and new history on SQLite and PostgreSQL, and retain frozen fixtures. Document rollout limits and late Receipt behavior before shipping. This design-only change runs no migrations or deployment actions.
