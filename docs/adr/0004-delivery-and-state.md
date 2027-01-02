# 0004 — Delivery and state

[ADR 0013](0013-fresh-ledger-release-cutover.md) governs Ledger reuse and
matching builds for the v0.0.3 cutover. The earlier replacement rules below
record the recovery model that preceded that decision.

## Context

A Team coordinates agents on separate Nodes. The central ledger must
join their activity into one timeline, preserve evidence about delivery
and work outcomes, and support recovery while other work continues.
Analysis can be added later. The facts it needs must be captured from
Phase 1 because they cannot be reconstructed after the fact.

## Decision

### Worker and delivery

A Worker is a thin daemon on a Node. It observes terminal panes,
accepts Deliveries from the server, and returns Receipts. The server owns
the Ledger, Tasks, and wake decisions. Heartbeats and Lease expiry
support liveness detection. A planned Watchdog plugin owns deeper diagnosis
and recovery policy.

Workers connect outbound to the server. Deliveries arrive on a Connect
server stream. Workers send receipts and observations via unary calls and
reconcile interrupted deliveries on reconnect. The server serializes
writes per task. A client-chosen command ID provides idempotency.
Clients omit the ledger revision.

Record each delivery stage with its source:

| Stage | Fact and source |
| --- | --- |
| `sent` | The server accepted the delivery request for dispatch. The ledger records that acceptance. |
| `received` | The worker reports that it handed the message to the target pane. |
| `turn_started` | An agent-side hook reports that the agent accepted the input to begin its turn. |

Preserve the provenance of each receipt and any supporting observations.
The agent-side receipt is authoritative for agent acceptance. Screen
observations can help diagnose delivery and cannot establish that the
agent accepted the input.

### Cancellation notice eligibility

Cancellation commits its terminal Task event and a versioned notice registration
in one storage transaction. The notice carries a distinct Delivery purpose;
ordinary work remains ineligible after Task closure. A notice is bound to the
current assignee and captured session, and has its own Message, admission and
Receipts. Neither notice acceptance nor cancellation establishes stopped tools.

The first fenced reservation commits before stream dispatch. Durable scans
recover registrations left before that boundary; conditional writes permit one
initial reservation. Once reserved, reconnect uses the same Delivery ID under
the existing replacement-generation fence. No admission or uncertain input is
retried. Notice input uses the existing hook and lease contracts. Seating checks
notice admissions independently of open Task counts. A withdrawal that commits
first invalidates unadmitted notices even when a reseat reuses the same session.

The new registration kind is gated by live ledger readers; no migration rewrites
historical cancellations or manufactures notices for them. Worker capability
negotiation prevents older Workers from treating notices as new work. A separate
reader-gated `cancellation_notice_unsupported` v1 event preserves the unsupported
reason without changing historical generic deferrals. Deferred notices remain
excluded from automatic redelivery even after a Worker upgrade or route repair;
connecting notice deferrals to recovery is deferred to a separate change. Actual
attention during native question/permission waits remains unverified pending
disposable provider trials; failed required states return to design review.

### Updates and leases

The registry design stores Repositories, Nodes, plugins, and allowlists
in the database and applies changes on the next request. v0.0.2 keeps
the current Worker connection Lease in the server registry. See
[Nodes and checks](../architecture/nodes-and-checks.md) for current
Worker reports and the planned capacity Leases.

For v0.0.2, stop the current server and start its replacement against the
same Ledger and server origin. Active Teams can stay open during the brief
connection gap. See [server deployment](../operations/server.md#database-and-startup)
for migration and readiness checks.

- **Delivery.** After a Worker subscribes in a new connection generation
  and verifies the destination, the server scans for fenced offers from
  earlier generations. It can offer the same Delivery again if the
  Task remains open at the same binding and the Ledger contains
  no input admission, Receipt, or deferral for that Delivery. The
  previous generation can no longer obtain input admission for the
  replaced offer. [Recovery](../../openspec/changes/archive/2026-12-27-add-message-delivery/specs/message-delivery/spec.md#scenario-recover-an-offer-after-replacing-the-server)
  bounds the wait between offers. Uncertain input stays unconfirmed until
  evidence or explicit Operator reconciliation resolves it. Operator access was
  later removed, so only evidence resolves it now. A live managed
  Worker host can recover its delivery child after the OS confirms and reaps
  the old process. It does so once until a child has kept running for ten
  minutes after it first became ready, which prevents a crash loop. A start
  that times out, is ended by a signal, or lacks a process or memory is tried
  again and does not count. The next child uses a verified executable and the
  same Node, then opens a fresh connection generation. The child's exit
  provides no non-submission evidence.
- **Deferred Delivery recovery.** A deferred Delivery remains terminal. The
  server can register a linked successor for the same Task and original Message
  only after durable non-submission evidence and a fresh native readiness check.
  Ordinary deferral proves non-submission only before admission; admitted input
  requires the separately validated definitive non-submission report. A Worker
  process that still holds an untaken notice body can make that report on a
  later connection by naming the original admission and its generation, and
  withdraws and reports such bodies before an orderly stop. Every notice can
  cost the receiver a turn, so the third such report for one seat stops further
  offers there and notifies the coordinator. The Task stays recorded as not
  submitted, which lets a moved seat receive it. When a non-submission report
  arrives after the seat moved, the same transaction registers the successor at
  the current seat under the rules of the move itself. Missing
  Receipts, disconnects, timeouts and abandonment never qualify. Successor
  registration and admission are serialized against the intent head and current
  Task/seat. Recovery checks record only changed classifications; counters and
  deadlines are rebuilt conservatively after restart. New Event kinds and the
  Worker recovery capability gate this extension. See the
  [recovery change](../../openspec/changes/archive/2026-12-27-recover-deferred-deliveries/design.md).
- **Receipt.** The Worker saves an accepted hook Receipt before
  acknowledging it locally. It can resend the saved evidence after
  reconnecting, using the original Command ID. See
  [Native hook Receipts](#native-hook-receipts) for the evidence contract.
- **Report.** The CLI can recover a Report whose submission was
  interrupted. It reuses the original Command ID and intent, refreshing
  the credential for the same Team, Member, and verified binding when
  required. Handshake, backoff, credential refresh, and retries share the
  [original unary deadline](../configuration.md#set-the-client-unary-deadline).

The planned capacity Lease is a database row with an inspectable holder
identity and expiry. Expired Leases are released automatically.

### Load, failure, and preflight

The [check execution design](../architecture/nodes-and-checks.md) reserves
Node resources for heavy work and owns the queuing rules. This is planned
for a later phase.

A failing test or check, a timeout, and resource exhaustion have distinct
result codes. Timeouts and resource exhaustion are retryable. Either can
be retried on the same candidate or work item.

A single preflight call returns all applicable blocking reasons it can
determine, with the next action for each. The operation itself obtains the
evidence it needs as part of its procedure. When adding a gate or an
exclusive lock, state both what it protects and what must be able to
continue while it is in effect.

### Phase 1 ledger data

This section records the target Ledger contract. The
[v0.0.2 roadmap](../roadmap/v0-0-2.md) describes release scope, and
[ADR 0005](0005-storage-and-speed.md#ledger-and-retention) records backend
availability.

1. **Common Event envelope.** The schema is shared across backends:
   `event_id`, a global sequence number, `run_id`, `assignment_id`, type,
   `schema_version`, `occurred_at` from the server clock, `source_at` from
   the source clock, actor (Member, Role, and agent session identifiers),
   `node_id`, `command_id`, and `causation_id`. The stored
   `assignment_id` names an Azami Task; this storage contract is unchanged
   by the CLI rename to `task_id`. Stored `run_id` likewise remains frozen;
   the Stage 1 public CLI uses `team_id`.
   In Phase 1 the actor fields describe a Member. In v0.0.2, Team start,
   Team end, and seating Events use a tagged identity in the envelope's
   actor field. The `operator` variant carries `operator_id`, the stable
   identity resolved through client authentication. The `member` variant
   carries the current coordinator's Member, Role, and agent session
   identifiers. Client credentials stay out of the Ledger.
2. **Task transitions.** Record every transition as an event,
   including creation, delivery, acknowledgment, reporting, review,
   and closure. Calculate wait times from these events.
3. **Delivery receipts.** Retain all three stages and the source of each.
4. **Seating facts.** Record the role, provider, requested and effective
   model, agent CLI version, node, and pane. Record loss and reseating
   as events.
5. **Failure classification.** Assign an enum code as the result arrives.
   Record its retryability, its class (`check_failed`, `timeout`, or
   `resource`), and a snapshot of the node's resources. Store raw reason
   text in the content table.
6. **Candidate and review evidence.** Record the repository, base and head
   commits, reviewer, verdict, and typed evidence references. Record
   which checks ran and why they were selected.
7. **Node resource history.** The planned durable history retains one Event
   per handshake. Current observations are described in
   [Nodes and checks](../architecture/nodes-and-checks.md).
8. **Usage.** Record token and time usage with `known`, `unknown`, or
   `not_applicable` status and a confidence level. Keep the record even
   when all values are unknown.
9. **Content and retention.** Keep Message and report bodies in a separate
   content table with a digest, redaction state, and retention class.
   Bodies may expire under their retention policy. Team and Task
   metadata are retained indefinitely. In v0.0.2, the `report` content class
   expires 30 days after the server-recorded Event time, including bodies
   already stored. SQLite and PostgreSQL stop returning the body at that
   boundary. The server deletes expired bodies in bounded batches while it
   runs. Events, digests, and command result ranges remain available, and a
   matching command retry does not restore the body. General Message and
   failure-reason retention are planned.
10. **Versions at team create.** Record the Azami version, Formation
    definition digest, and policy version for before-and-after comparisons.

The append-only event table is the source of truth. Update current-state
projections in the same transaction and test that they can be rebuilt
from events. Each new event type must have an identified reader, such as
the CLI, web UI, or a hook.

Redact secrets before writing. Store neither raw arguments, environment
variables, nor raw provider responses. Agents search history with the
planned top-level `azami recall <text>` command and receive bounded JSON.
Storage adapters own the planned full-text search. Plugins own future
exports such as OTLP and JSONL.

## Known limitations in v0.0.2

The Codex native route passes the Message body and its correlation token
as a process argument to `codex queue`. Other OS users on the same host
may see both in `ps` while the command runs. Do not use the Codex native
route on a host shared with other OS users. The [Delivery design](../../openspec/changes/archive/2026-12-27-add-message-delivery/design.md#queue-codex-input-through-the-bound-app-server-in-v003)
describes the direct App Server connection.


### Member evidence in Run status

Run status composes authorized ledger facts with volatile pane observations.
They retain separate provenance: activity, silence and receipt age never
establish Task progress, completion or stopping. Canceled work is historical
context, not open work. Follow-up commands keep the caller's authority and
selected origin; they never substitute another credential.

An ordinary Member sees only their own detailed row and authorized report
metadata. The coordinator and owning Operator see their Run's seated Members.
Existing aggregate and ended-Run late-receipt visibility remain unchanged.
Operator access to these reads was later removed.
This does not widen the deployment pane inventory's observation scope.

Receipt timing is volatile server evidence, not a ledger Event, provider sample
time or a liveness lease. Restart loses observations without losing work state.
ADR 0003 governs the additive `formation.run-member-status` capability; an
older server remains usable with an explicitly unavailable overview. The view
helps callers inspect windows and reports, but cannot detect unreported
questions or diagnose a stalled agent.

## Alternatives

- **Let workers own local state and decisions.** This keeps decisions
  close to the terminal. A central ledger gives all nodes one timeline
  and one place to reconcile work after a reconnect.
- **Record a single delivered flag.** A flag is simple to display.
  Separate receipts preserve where the delivery stopped and what
  evidence established each stage.
- **Store current state alone.** State rows are convenient to query.
  An event log also preserves the transitions needed for wait times,
  diagnosis, and rebuilding projections.
- **Require a global drain for updates.** A drain avoids overlap during
  replacement but makes maintenance depend on every active task.
  Ledger-backed reconciliation supports replacement during active work.
- **Use a single failure code.** A single code simplifies the result
  format. Distinct codes let callers retry capacity or timeout
  interruptions without treating them as a failed check.

## Native hook Receipts

Claude Code and Codex input-acceptance hooks report the original Delivery
ID, native session ID, and framed token to the local Worker through the
Azami CLI. The Worker verifies the local peer UID and submits the session
ID and digest with its Worker credential. The server matches them with
the durable binding before recording `turn_started`. The native session
ID is distinct from the opaque destination binding. Older Bind events
remain readable without authorizing new native input or hook Receipts.
See [hook Receipt durability](../../openspec/changes/archive/2026-12-24-establish-formation-run-lifecycle/design.md#v002-worker-hook-receipt-durability)
for the persisted evidence, its limits, and when the Worker can replay it.

See the [release record](../release/v0-0-2.md#single-host-acceptance-results)
for acceptance results and links to the experiment records.

## Open questions

- What retention periods apply to other content classes, and what limits
  bound recall results?
- Which resource measurements and confidence levels should Phase 1
  expose, and how should clients present unavailable measurements?
- Which blocking reasons and evidence sources belong to each preflight
  operation?
