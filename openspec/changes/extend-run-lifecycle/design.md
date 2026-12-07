## Context

A Member represents an agent session seated in a Role within a Run. The
existing lifecycle permits a new occupant and records Assignment handover
as a separate fact. This change gives a coordinator explicit commands with
durable outcomes when seating changes or a Run ends.

- [Formation vocabulary](../../../CONTEXT.md#formation)
- [Assignment handover and lifecycle history](../establish-formation-run-lifecycle/specs/formation-run-lifecycle/spec.md)
- [Ledger versions and command retries](../persist-run-ledger/specs/run-ledger/spec.md)
- [CLI conventions](../../../docs/conventions/cli.md)
- [Integration queue states](../../../docs/architecture/nodes-and-checks.md#integration-queue-states)

## Goals

- Preserve Assignment identity, authorship, and history across a change of
  occupant, with an explicit record of who takes responsibility.
- Make command outcomes recoverable after a lost response or a restart.
- Define a recorded end to the Run while preserving history and any
  integration evidence.

## Decisions

### Configuration and responsibility

- Resolve deployment settings through `azami-config`. The lifecycle
  introduces no new knobs. Its authority, one-occupant rule, and closure
  prerequisites are invariants, and the version and error codes are
  compatibility contracts.
- Follow [ADR 0002](../../../docs/adr/0002-layout-and-boundaries.md).
  Keep seating, Assignment ownership, and Run invariants in
  `domain/formation`. Put command orchestration and authorization in
  `packages/application`. Keep versioned encoding, command results, and
  transaction support in `packages/storage`.
- Resolve session eligibility from normalized observations supplied by the
  Worker. Use `AgentDefinition` and the corresponding adapter for
  provider-specific discovery and delivery. The application consumes common
  session identities and capabilities without branching on provider names.
- The shared configuration and agent definition changes own those contracts.
  The Herdr picker consumes the lifecycle commands and owns session
  selection. CLI and MCP clients share the server's authorization and
  lifecycle rules. Integration queues supply recorded dispositions, while
  the lifecycle owns the decision to end a Run.

### Seating and authority

The current coordinator authorizes all three commands. Each seating command
identifies the expected occupant, so a stale request cannot vacate or replace
a later Member. Seating into a vacant Role remains part of the existing
lifecycle. A coordinator may move the coordinator Role to another session,
with its authority changing at commit. Keep that Role occupied while the
Run is active.

Removal with open Assignments is refused. Explicit transfer preserves an
assignee for each open Assignment and makes the coordinator's intent
auditable. Returning Assignments to an unassigned state would add a new
lifecycle and leave ownership unresolved. Transfer requires a distinct,
eligible session, a new Member identity, and the exact open Assignment set
approved for handover. Validate the set under the same write serialization
as the seating change. Record the handovers in stable Assignment ID order.

After transfer, route subsequent work to the successor. Fence the old
Member's outstanding deliveries and reject lifecycle actions sent under
its former authority. Preserve historical receipts and reconcile in-flight
delivery evidence using its original identity. Handover itself sends no
Message and does not acknowledge the Assignment.

### Atomic start and seating changes

Start validates the Formation and a complete initial seating request before
publishing the Run. The request includes the coordinator and can seat
other Roles. Write the existing v1 `run_started` and `member_seated` Events
as one command. The server assigns the Run and Member identifiers once.

A confirmed plan can add, remove, transfer, and explicitly reseat Members.
An addition targets a Role that is vacant at the end of withdrawals. A
removal names the expected Member. A transfer names the expected Member,
a destination session that was unseated at the base, and the complete open
Assignment set to hand over. An explicit reseat names the expected Member,
its source Role, and a different destination Role in the same Run. It
keeps the Member and session identities together as the Role changes.

Under one write transaction, validate all entries against the same base.
Compute the final seating by withdrawing the named occupants and then
placing the intended Members. A Role allows one withdrawal and one
placement per plan. A destination freed by another entry can receive a
Member in the same plan, including during a swap. The final seating has
one Member per Role, one Role per session, and an occupied coordinator
Role. Check session bindings when applying the plan and fence deliveries
addressed under the old Role.

Reject a reseat when the moving Member has open Assignments at the base.
The coordinator can close them or previously hand them over using the
existing explicit handover. This keeps open work tied to its approved
Role and preserves closed history and earlier attribution after a move.
The same-Role transfer keeps its separate rules for Assignment handover.

Use the last committed lifecycle Event sequence for that Run as its
opaque revision. Sequence gaps and Events for other Runs leave this
revision unchanged. The server compares the confirmed revision inside the
same transaction that validates and writes the plan. Reject stale plans
even when a later edit touches a different Role. This conservative check
preserves what the coordinator confirmed. Return the current revision so
the client can refresh the plan and ask for confirmation again.

Authorize and validate all entries before committing any of them. Emit
Role changes in Formation Role order, using the source Role for a reseat. Record each transfer's handovers
immediately after its transfer Event in Assignment ID order. Preserve the
coordinator's authority at the start of the batch for every entry, even
when the batch changes that Role's occupant. Replay stages withdrawals
and placements across the complete plan before exposing its seating.
Apply explicit handover facts in recorded order using the batch actor. Report the first rejected entry in
request order with its index and Role, adding an Assignment identifier
when relevant. Attribute a repeated destination or session to the later conflicting entry,
and a vacant coordinator Role to its withdrawal entry. Plan-wide failures
report their code without an entry index. The error report excludes session credentials and submitted text.

Return a remembered outcome before applying freshness checks for a new
plan, subject to authentication and permission to read the original
outcome. Include the expected revision and normalized Role operations in
intent comparison and exclude server-allocated identifiers. Derive the
committed plan's base revision from the preceding lifecycle Event for
that Run. Use the same command-result transaction for start and apply,
and launch downstream work only after it commits.

### Candidate decisions and Assignment closure

Evaluate a fixed code candidate against repository-owned policy and bind
the result to its repository, range, and policy and check evidence.
A passing candidate records automatic acceptance with the server policy
evaluator as actor. An unmet rule produces evidence for an exception
decision. Only the current coordinator can accept or decline that
exception, with their Member identity and rationale recorded as the
actor and reason. Acceptance permits integration under the repository's
workflow. It does not establish that integration happened.

For an Assignment with a code candidate, verify that the reported candidate
head is an ancestor of the observed tip of the configured integration ref
in the same repository. Store the candidate head, ref, observed tip, and
evidence with the integration Event, and close the Assignment in that
transaction. A merge-queue state or patch equivalence alone does not
satisfy closure. This includes retrospectively reported candidates that
are already ancestors of the integration tip. A separate coordinator
acceptance closes an Assignment without a code candidate.

The lifecycle consumes policy evaluations and Git evidence; the repository
owns its rules and integration workflow. These closure rules extend the
Phase 1 reporting and closure contract for v0.0.2.

### Run completion

Completion records a terminal Run even if Roles are still occupied. It ends
their active authority and leaves prior seating visible in history.
The coordinator resolves all open Assignments and waits for a confirmed
terminal disposition of each pending integration, including integrations
tracked by an external queue. A blocked or unknown integration stays
unresolved until there is a recorded terminal result. The Run end command
does not modify repository refs or cancel an integration. Serialize its
prerequisite check with Assignment changes and integration admission.

### Event format and compatibility

| Event | Payload facts | Replay effect |
| --- | --- | --- |
| `member_unseated` | Acting coordinator, Role, outgoing Member | Vacate the Role. |
| `member_transferred` | Acting coordinator, Role, outgoing Member, successor Member and session identity | Replace the occupant and transfer Role authority. |
| `member_reseated` | Acting coordinator, Member, source Role, destination Role | Move the same Member and session within the Run. |
| `assignment_handed_over` | Existing handover fields | Assign the named open Assignment to the successor. |
| `candidate_decided` | Server policy evaluator or coordinator actor, fixed candidate, decision and evidence | Retain the policy or exception decision. |
| `candidate_integration_verified` | Verifier actor, candidate, configured ref, observed tip, ancestry evidence | Record verified integration and close the Assignment. |
| `assignment_closed` | Existing closure fields | Close work without a code candidate on coordinator acceptance. |
| `run_ended` | Acting coordinator | Mark the Run ended and expire its active seating authority. |

The shared envelope carries Run, sequence, time, command ID, and actor
provenance. Session identity is an opaque reference. For policy and verification facts,
v2 identifies the server evaluator or verifier as a typed actor in the
payload. Coordinator decisions preserve the coordinator Member identity. Each transfer stores
the replacement Event first, then explicit handovers in the same command
transaction. Replay applies that ordered batch and exposes its committed
result. In a coordinator transfer, the handovers belong to the original
coordinator's authorization at the batch start. Preserve that actor in
each Event. Verify authority and the resulting projection at command
boundaries. An incomplete seating or transfer batch is invalid history.

Keep existing payload bytes and decoders for schema v1, including
`assignment_handed_over`. Give the new Event kinds frozen schema v2 payloads. Continue writing the existing v1 Event kinds with their original
codec. A compatible reader decodes mixed histories in recorded order and
fails closed on unsupported versions. Replay honors valid older seating
history, including replacements already recorded under the v1 rules.

Before enabling v2 writes, require an explicit forward migration to raise
the minimum compatible server generation to one that understands v2 and
its replay semantics. Quiesce earlier writers before applying that
migration. Keep v2 writes disabled until the compatibility floor is
persisted. Existing rows remain unchanged. The release notes declare the
point after which rolling back to a v1-only binary is unsupported.

### Command and error behavior

Validate authorization and command intent before creating a new outcome.
For an authorized retry, use the persisted result and its original
sequence range even if the Run has since ended. Returning a historical
outcome does not restore authority or trigger another delivery. Compare
the operation, authenticated actor, expected identities, and explicit
handover set before returning a remembered result.

Map stable typed outcomes to CLI failure reports with the same values in
human-readable and JSON modes. Distinguish lifecycle conflicts from
permission failures, invalid arguments, and runtime failures. The
operation contract leaves CLI command spelling to the implementation,
which supplies concrete next commands in each report.

| Failure code | Exit | Retry safe | Next action |
| --- | ---: | --- | --- |
| `coordinator_required` | 6 | No | Use a session authorized as the current coordinator. |
| `role_occupant_changed`, `handover_set_changed` | 5 | No | Inspect seating and open Assignments before submitting a new intent. |
| `member_has_open_assignments`, `coordinator_role_required` | 5 | No | Close or explicitly hand over open work, or transfer the coordinator Role. |
| `seating_plan_conflict` | 5 | No | Refresh seating and correct the indicated conflict. |
| `seating_plan_stale` | 5 | No | Refresh Run state and confirm a new plan. |
| `invalid_arguments` | 2 | No | Correct the indicated entry or plan shape and inspect command help. |
| `target_session_ineligible` | 5 | No | Inspect session availability and select an eligible destination. |
| `run_has_open_assignments`, `run_has_unresolved_integrations` | 5 | No | Inspect pending work and wait for or resolve the terminal disposition. |
| `candidate_decided` | Server policy evaluator or coordinator actor, fixed candidate, decision and evidence | Retain the policy or exception decision. |
| `candidate_integration_verified` | Verifier actor, candidate, configured ref, observed tip, ancestry evidence | Record verified integration and close the Assignment. |
| `assignment_closed` | Existing closure fields | Close work without a code candidate on coordinator acceptance. |
| `run_ended` | 5 | No | Inspect Run history or start a new Run. |
| `ledger_command_conflict` | 5 | No | Inspect the recorded result and use a fresh command ID for new intent. |
| `ledger_migration_required` | 5 | No | Run the explicit migration with the same server configuration. |


## Verification and latency

Exercise the domain transitions and command handlers separately, then run
SQLite integration scenarios with real transactions. Cover stale occupants
and handover sets, lost responses, interrupted writes, mixed v1/v2 replay,
a Run end racing with integration admission, duplicate Roles or sessions,
an invalid later plan entry, concurrent plans for the same revision, and atomic reseats with a swap, an
open Assignment, or an unfilled coordinator Role. Run the same transfer
contract against normalized sessions from different adapters and compare
the resulting Events and failures.

Capture elapsed time at the server command entry point from request
acceptance to durable outcome. Also record SQLite write-lock hold time
and replay duration through the saved sequence. Use public synthetic Runs
with small and large histories, transfers with zero, one, and many open
Assignments, atomic starts and plans of different sizes, and replays with
later Events. Report p50, p95, and p99,
sample counts, and errors for each fixture. Report disjoint and competing
Run workloads separately.

Apply the [experiment contract](../../../docs/experiments/README.md).
For existing seating and replay paths, verify equivalent outcomes and
measure A/A variation before alternating paired A/B runs. For new commands,
record a baseline with pinned inputs and compare later candidates against
it. Predeclare latency budgets and stop conditions in the measurement
record before collecting results.

Keep the record, safe fixtures, and publishable raw outputs in
`docs/experiments/storage/`. Record each resulting adoption decision in
its own file under `docs/experiments/decisions/`.


### v0.0.2 acceptance on one host

Run a SQLite-backed server and Worker on one host with actual coordinator
and Member terminal panes. Deliver a single Assignment and restart the
server after the Worker hands off the message, before the server has
recorded the final delivery receipt. Keep the Worker available so it can
return evidence of the original handoff after reconnect. Reconnect and reconcile using the
same Run, Assignment, and Delivery identities. Compare the durable
receipt history and the target pane's observed inputs. Pass when the
Member receives the Assignment once, the original receipt is recovered,
and no additional delivery or Assignment is created.

### Later acceptance across three Nodes

Keep the formal three-Node acceptance Run described in the
[Phase 1 lifecycle specification](../establish-formation-run-lifecycle/specs/formation-run-lifecycle/spec.md#requirement-demonstrate-the-phase-1-lifecycle-across-three-nodes)
for a later release. Its distinct Nodes, connected sessions, and
end-to-end evidence remain part of that separate acceptance Run.
