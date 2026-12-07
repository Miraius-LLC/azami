# 0004 — Delivery and state

## Context

A Run coordinates agents on separate Nodes. The central ledger must
join their activity into one timeline, preserve evidence about delivery
and work outcomes, and support recovery while other work continues.
Analysis can be added later. The facts it needs must be captured from
Phase 1 because they cannot be reconstructed after the fact.

## Decision

### Worker and delivery

A Worker is a thin daemon on a Node. It observes terminal panes,
delivers messages from the server, and returns receipts. The server owns
the ledger, assignments, and decisions about when to wake agents. The
server handles liveness through heartbeats, lease expiry, and loss
detection. A Watchdog plugin handles deeper diagnosis and recovery policy.

Workers connect outbound to the server. Deliveries arrive on a Connect
server stream. Workers send receipts and observations via unary calls and
reconcile interrupted deliveries on reconnect. The server serializes
writes per assignment. A client-chosen command ID provides idempotency.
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

### Updates and leases

Repositories, nodes, plugins, and allow lists are registry data in the
database. Changes take effect on the next request without a restart.
Rolling replacement of a server or worker requires no global drain.
The ledger preserves in-flight work, the handshake handles supported
version skew, and reconnecting workers reconcile interrupted deliveries.
Replacing a server while assignments and deliveries are in flight must
preserve them without loss or duplication.

A lease is a database row with a holder identity and an expiry. Anyone
can inspect who holds it and when it expires. Expired leases are released
automatically.

### Load, failure, and preflight

Reserve node resources for heavy work such as builds, tests, and checks.
The server enforces a concurrency limit per node and queues excess work.

A failing test or check, a timeout, and resource exhaustion have distinct
result codes. Timeouts and resource exhaustion are retryable. Either can
be retried on the same candidate or work item.

A single preflight call returns all applicable blocking reasons it can
determine, with the next action for each. The operation itself obtains the
evidence it needs as part of its procedure. When adding a gate or an
exclusive lock, state both what it protects and what must be able to
continue while it is in effect.

### Phase 1 ledger data

1. **Common event envelope.** Every backend stores the same fields:
   `event_id`, a global sequence number, `run_id`, `assignment_id`, type,
   `schema_version`, `occurred_at` from the server clock, `source_at` from
   the source clock, actor (Member, Role, and agent session identifiers),
   `node_id`, `command_id`, and `causation_id`.
   In Phase 1 the actor fields describe a Member. In v0.0.2, Run start,
   Run end, and seating Events use a tagged identity in the envelope's
   actor field. The `operator` variant carries `operator_id`, the stable
   identity resolved through client authentication. The `member` variant
   carries the current coordinator's Member, Role, and agent session
   identifiers. Client credentials stay out of the Ledger.
2. **Assignment transitions.** Record every transition as an event,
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
7. **Node resource history.** Retain resource reports as a time series
   with one event per handshake.
8. **Usage.** Record token and time usage with `known`, `unknown`, or
   `not_applicable` status and a confidence level. Keep the record even
   when all values are unknown.
9. **Content and retention.** Keep message and report bodies in a separate
   content table with a digest, redaction state, and retention class.
   Bodies may expire under their retention policy. Run and assignment
   metadata are retained indefinitely.
10. **Versions at run start.** Record the azami version, Formation
    definition digest, and policy version for before-and-after comparisons.

The append-only event table is the source of truth. Update current-state
projections in the same transaction and test that they can be rebuilt
from events. Each new event type must have an identified reader, such as
the CLI, web UI, or a hook.

Redact secrets before writing. Store neither raw arguments, environment
variables, nor raw provider responses. Agents search history with the
top-level `azami recall <text>` command and receive bounded JSON. Storage
adapters handle full-text search. Plugins handle exports such as OTLP
and JSONL.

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
  replacement but makes maintenance depend on every active assignment.
  Ledger-backed reconciliation supports replacement during active work.
- **Use a single failure code.** A single code simplifies the result
  format. Distinct codes let callers retry capacity or timeout
  interruptions without treating them as a failed check.

## Open questions

- Which agent hooks will provide the final receipt, and how will a
  reconnect correlate an interrupted delivery with later receipts?
- What retention periods apply to each content class, and what limits
  bound recall results?
- Which resource measurements and confidence levels should Phase 1
  expose, and how should clients present unavailable measurements?
- Which blocking reasons and evidence sources belong to each preflight
  operation?
