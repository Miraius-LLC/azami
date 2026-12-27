# Design

## Context

See [proposal.md](proposal.md) for motivation. Facts inspected at source commit
`d51f9397160c40b48382df7a0039f88780d0f850`:

- `domain/formation/src/run.rs:726` registers multiple distinct Deliveries for
  an open Task; this does not provide an intent-wide duplicate-input guard.
- `:795` excludes deferrals from reconnect reoffers; `:887` records ordinary
  deferrals only without admission or Receipts; `:967` separately records
  definitive non-submission after admission. Storage validates the referenced
  admission's Delivery, Node and generation (`packages/storage/src/ledger.rs:1008`).
- The server recovery loop scans pending reoffers within a Worker subscription
  (`apps/server/src/workers/registry.rs:795`). It is a useful scheduling owner,
  but its generation-scoped candidate scan is not a deferred recovery queue.
- Worker reasons map to six broad reasons (`apps/worker/src/delivery.rs:111`).
  `no_eligible_native_route` includes invalid frames, unsupported runtimes and
  unavailable endpoints (`:810`, `:834`, `:847`); the broad enum alone cannot
  choose a retry policy.
- Status currently exposes a deferred count and latest notice
  (`apps/cli/src/formation.rs:523`), and inbox exposes notices (`:1171`).
- ADR 0004 lines 53–61 explicitly exclude deferred Deliveries from reoffers.
  The pending `add-message-delivery` specification owns that same contract.

The seven-Task/two-capacity-deferral incident is user-reported, not reproduced
here. The reviewed need is input to this design; frequency, recovery latency
and storage cost are not measured. All behavior below is proposed.

## Goals / Non-Goals

**Goals:** Make automatic recovery a continuation of the original authorized
handoff; retain durable evidence and avoid asking agents to manage attempts.
Preserve Task and Message identity while separating each attempted handoff.

**Non-Goals:** Exactly-once agent execution, recovery of uncertain input,
a generic retry CLI, Task recreation, runtime spawning, changes to live
services, or implementing guarded Herdr text submission. Native route selection
continues to prefer the declared Codex queue or Claude Code socket route.
A future guarded host route remains a last-resort route owned by its separate
change; it cannot override admission or uncertainty rules here.

## Decisions

### 1. Classify proof independently from the cause

The domain owns one typed recovery decision used by scheduling and projections.
The Worker reports facts; the server derives policy. Never trust a Worker-sent
`retryable` boolean as authority.

| Evidence and cause | Policy |
| --- | --- |
| Durable ordinary deferral with no admission/Receipt; `worker_at_capacity`, `worker_unavailable`, `observation_unavailable` | Wait, then check current readiness automatically. |
| Same proof; `no_eligible_native_route` with supported runtime and temporarily unavailable executable/socket/capability | Wait for the native route, with periodic read-only checks. |
| Definitive non-submission matched to the exact admission; `unavailable`, `rejected_before_input`, or `deadline_expired` | Retry only if typed adapter evidence establishes no input and diagnosis finds a recoverable cause. The reason name `deadline_expired` alone is not proof. |
| `binding_changed`, post-admission `session_mismatch`, oversized payload, invalid frame, unsupported runtime | Block this original intent; do not target another conversation or rewrite the body. |
| Missing receipt, uncertain submission, disconnect after admission, lease expiry, abandonment | No automatic successor; retain existing read-only reconciliation. |
| Unknown reason, ambiguous historical identity or inadequate proof | Block with an explicit reason. |

A durable post-admission proof must retain route, definitive outcome, admission
Event ID, reporting Node and generation. Do not reconstruct it merely from
`state.deferred`; replay must retain the distinction currently represented by
`ConfirmDeliveryNoInput`. The ordinary `DeferDelivery` boundary remains intact.

A reconnect or endpoint becoming available is a scheduling hint, never evidence
about an earlier input. For historical broad no-route outcomes, a read-only
check may classify current recoverability only after historical non-submission
has independently been proven. It cannot repair unknown input history.

### 2. Keep an immutable chain of Delivery attempts

Use the original Delivery ID as the handoff-intent root, linked to the original
Message/Task creation intent and Task generation. Each successor has a new
Delivery ID, predecessor, attempt ordinal and the same original Message body,
Task, generation and destination. Render its new correlation frame normally;
do not copy the old token or admission. Keep the old deferral terminal.

Add a domain transition such as `RegisterDeliverySuccessor` that atomically
records the link and successor registration. Its preconditions are stricter
than `register_delivery`: predecessor is the current head; no successor exists;
all earlier attempts have definitive non-submission; no accepted, abandoned or
unresolved input exists anywhere in the intent; Task/Run/seat remain eligible;
no Report already indicates manual continuation of this Task. Failures derive
from typed classifications, including stale head, missing proof, destination
change and unsupported compatibility.

Storage invokes this transition under the existing serialized Ledger write,
with expected predecessor and a deterministic internal command identity derived
from `(root, predecessor)`. Matching retries return the same successor. The
same transaction records its fenced offer reservation; sending occurs only
after commit. Every registration path for that same original Message intent
must join/check this identity, rather than allocate another root to bypass it.
Separate authorized Messages are not conflated just because they share a Task.

Input admission additionally verifies the intent head and all earlier evidence
under the same serialization. Domain registration alone is insufficient:
reconnect, task-command retries, observation wakes and periodic retries can race.
Close, cancel, handover, reseat, Run end and Reports use that same authoritative
state; recheck immediately before admission. If a Report wins the race, no new
input is admitted. If admission wins, a later Report cannot recall that input.

A reserved successor with no outcome uses the existing fenced reoffer path,
including after server replacement. A deferred predecessor never does. Old
Workers cannot admit the predecessor after deferral or replace the successor's
binding. Late Receipts keep their original identity; reject contradictory proof
through existing evidence validation, expose the conflict, and freeze further
recovery if one is detected. Never treat it as evidence for the successor.

**Alternatives:** Clearing a deferral changes historical meaning and does not
solve duplicate admission. Calling `register_delivery` alone allows competing
successors. Keeping one Delivery ID would require versioning every admission,
binding, Receipt and command key by attempt; separate linked IDs preserve those
existing per-Delivery contracts with a smaller change in their meaning.

### 3. Recheck readiness without sending input

Add capability `worker.delivery_recovery` and a read-only recovery-check action
on the existing Worker Delivery stream, plus a typed result on the Worker
service. The check names root/head, current connection generation, expected
binding revision and a check ID. Reuse native endpoint selection and payload
validation; do not bind a token, request admission, enqueue text, or write to a
socket. Results distinguish ready, temporary unavailable, capacity, observation
unavailable, changed session, invalid frame, unsupported runtime and oversized
payload. An unknown value is blocked, never ready.

This read-only action is needed to distinguish historical broad route reasons
and avoid making new Delivery attempts just to discover an unchanged PATH
problem. It is internal protocol, not a new user command. The Worker may report
capacity without expensive endpoint checks. Response loss only delays another
check; it cannot authorize input. The server validates reporting credential,
head/check identity, generation and binding against the current observation.
A positive result is advisory: the actual successor repeats live route, binding
and admission checks, so a race with capacity or session change can defer safely.

Before creating a successor, the server also checks immutable original frame
validity, recoverable evidence, supported peers and availability of the original
body. Missing body means blocked, not reconstructed text. No whole-Message
content or correlation token is included in recovery diagnostics.

### 4. Extend the existing server recovery scheduler

Keep ownership in the existing Worker subscription/recovery machinery, with
application policy and storage-owned candidate reads. Add a durable deferred
candidate query independent of the old-generation reoffer cursor. Scan current
intent heads only, including same-connection capacity deferrals. Restart rebuilds
candidates from Ledger events; in-memory timers and notifications are hints.

Wake on deferral/proof commit, Worker reconnection, observation updates and
recorded handoff progress. A timer guarantees progress even without an observable
endpoint or capacity event. Proposed defaults: retries after 1, 2, 4, 8, 16, 32,
then 60 seconds, capped at 60 seconds while eligible. Readiness notifications
can wake scanning, but cannot bypass the current next-check time. These are
policy defaults for review, not measured latency claims or user configuration.

The first newly discovered check also arms a wake at its due time. That
wake uses the ordinary registration-ordered page for both first checks
and retries, then verifies the current route. Publishing a committed
successor wakes the originating Worker generation. Periodic scans remain
the fallback. Keep the existing Message notice pace until the sender can
account for available Worker notice slots. Each notice requires its own
reservation and current binding.

Persist a versioned recovery-state Event only when the classified check outcome
changes. Keep consecutive failures, check IDs and next-check deadlines in the
connection scheduler, not in the Ledger. Repeated identical results write no
Events. Restart conservatively rebuilds backoff at its capped delay from the
last durable state; it never infers non-submission from elapsed time. Definitive
non-submission evidence and successor links remain durable and immutable. On reconnect, skip checks while the server knows there is no
live capable Worker/current projection, and resume once available. No events
are written merely for polling an unchanged disconnected state. Every completed check advances the in-memory schedule, whether or not its
classified state changed. A recovery transition remains durable. A lost check
response is retried read-only after the bounded check deadline.

Use at most one recovery check/offer awaiting admission outcome per Node, with
bounded batches (32 registration identities per scan), ordered by original
Ledger sequence with a rotating cursor. Check each candidate against its
in-memory due time; advance past ineligible and completed registrations so
later pages are not stranded. Persist no scheduling order or deadline.
Interleave ordinary offers and recovery offers fairly. A bounded outstanding
offer timeout lets other candidates progress but does not prove non-submission
or permit a competing attempt for the timed-out intent. Temporary failures wait
for their next eligible scan with backoff; no finite retry cap strands an
otherwise eligible Task. Cancel/close/end or manual Report stops its schedule.

### 5. Make the recovery intent visible

Add a per-intent read projection with `root_delivery_id`, `current_delivery_id`,
`attempt_count`, `recovery_state`, `reason_code`, `proof_kind`,
`next_retry_at` (nullable) and latest matching evidence. Proposed states:
`waiting`, `retrying`, `recovered`, `blocked`, `uncertain`, `stopped`.
`recovered` requires confirmed handoff or turn-start evidence; a queue insertion
without that evidence remains unconfirmed, never a fabricated Receipt. Admission
awaiting evidence is shown as retrying with an explicit unconfirmed outcome;
once classified ambiguous it is uncertain and automatic input stops.

Status adds current waiting/blocked/uncertain counts and per-intent summaries;
large lists use explicit pagination or point to the paginated inbox, never
silently truncate. Keep the existing deferred count's historical semantics and
label it as historical in human output; add current counts rather than silently
changing an existing JSON field. Inbox groups attempt notices by original intent
while retaining event sequence/history and exposing each Delivery ID. Recovered
heads no longer appear as current unresolved deferrals. Show next retry and
cause during waiting so a coordinator need not inspect every pane.

Use the same typed decision for English/Japanese guidance and JSON. Blocked
payloads suggest reading the original Task through inbox and shortening future
messages; changed sessions suggest inspecting seats/panes; unknown input keeps
existing reconciliation/approval guidance. No prompt tells agents to invent a
retry command or blindly recreate a Task. All existing read authorization stays
in force; internal recovery uses the original authorization plus current Task
and seat checks rather than impersonating a Member with renewed credentials.

## Risks / Trade-offs

- **A false non-submission assertion could duplicate work** → preserve the
  adapter's definitive-evidence boundary and test lost responses at every stage;
  this does not promise exactly-once agent execution.
- **Repeated checks could add Ledger records** → record classified state changes
  only, retain counters/deadlines in memory and rebuild conservative backoff; measure storage cost only through the project's
  experiment process if later used to justify an optimization.
- **Manual work before any Report is invisible** → stop on Reports, document
  that inbox continuation should report progress promptly; do not claim Azami
  can observe arbitrary work in a pane.
- **Old data may contain several independent Delivery registrations** → recover
  only an unambiguous original Message intent with all competing attempts accounted
  for; block rather than guess lineage from Task ID alone.
- **Native readiness can race actual admission** → repeat checks on handoff and
  apply the same evidence rules to any further deferral.

## Migration Plan

1. Keep historical payloads unchanged. Add gated Event kinds/versions for
   successor registration and recovery-state results in the storage Event
   registry. Replay builds lineage, proof and recovery state without rewriting old
   deferrals. No database schema migration is planned: use the existing Ledger
   and bounded reads first. If implementation requires an index/table migration,
   give it an explicit policy in `packages/storage/src/compatibility.rs` and
   verify both supported backends before activation.
2. Add protocol fields/actions/results and generated bindings; negotiate the
   recovery capability. Do not send checks or successors to unsupported Workers.
   Activate writes only when every required live Ledger reader supports the new
   Event versions. Expose `recovery_unavailable` as a blocked reason meanwhile.
3. On activation, eligible historical capacity/availability/observation deferrals
   can enter recovery after identity/proof checks. Historical no-route records
   require read-only classification; invalid frames, ambiguous lineage and
   admitted input without exact proof remain blocked. A stored abandonment never
   becomes evidence through this migration.
4. Before activation, old behavior remains safe. After new Event activation,
   rollback is only to a reader supporting those versions; do not advertise
   unrestricted downgrade or erase events. Disabling recovery scheduling leaves
   already admitted inputs to reconcile and preserves existing inbox continuation.
5. Update ADR 0004 and operator guidance with successor semantics, compatibility
   and the difference between waiting/blocked/uncertain. Archive this delta only
   after `add-message-delivery` has established the base. Keep `research.md`
   unchanged and outside the implementation commit history.

## Verification Plan

Use deterministic clocks and disposable fixtures, not the active Run: seven
Tasks/two capacity deferrals on an unchanged connection; PATH recovery without
restarting the Task; lost check response; server restart before/after successor
commit; two scheduler races; stale Worker admission; post-admission definitive
proof versus unknown input; report/cancel/handover races; oversized/invalid and
changed-session stops; old histories, unsupported readers and Workers; projected
status/inbox localization and historical counts. Run storage/replay cases on
SQLite and disposable PostgreSQL, regenerate protocol bindings, and run the
workspace check during implementation. Record executed checks, failures and
unexecuted cases separately in the implementation verification record; this
plan alone is not evidence that any check ran.

Executed results and remaining verification are recorded in
[the implementation verification record](../../../../docs/reviews/deferred-delivery-recovery-verification.md).
