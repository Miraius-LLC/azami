## Context

A Member represents an agent session seated in a Role within a Run. The
existing lifecycle permits a new occupant and records Assignment handover
as a separate fact. This change gives a coordinator explicit commands with
durable outcomes when seating changes or a Run ends.

- [Formation vocabulary](../../../CONTEXT.md#formation)
- [Assignment handover and lifecycle history](../establish-formation-run-lifecycle/specs/formation-run-lifecycle/spec.md)
- [Ledger versions and command retries](../../specs/run-ledger/spec.md)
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
  introduces no settings of its own. Its authority, one-occupant rule, and closure
  prerequisites are invariants, and the version and error codes are
  compatibility contracts.
- Follow [ADR 0002](../../../docs/adr/0002-layout-and-boundaries.md).
  Keep seating, Assignment ownership, and Run invariants in
  `domain/formation`. Create `packages/application` in v0.0.2 for command orchestration
  and authorization shared by the server operations. Keep versioned encoding, command results, and
  transaction support in `packages/storage`.
- Resolve session eligibility from normalized observations supplied by the
  Worker. Use `AgentDefinition` and the corresponding adapter for
  provider-specific discovery and delivery. The application consumes common
  session identities and capabilities without branching on provider names.
- The shared configuration and agent definition changes own those contracts.
  The Herdr picker consumes the lifecycle commands and owns session
  selection. CLI clients and future MCP operations share the server's authorization and
  lifecycle rules. Integration queues supply recorded dispositions, while
  the lifecycle owns the decision to end a Run.

### Contract ownership

This change owns Run start and end Events and lifecycle actor provenance.
ADR 0008's change owns the `CONTEXT.md` definitions for Operator, Candidate
acceptance, Integration outcome, and shipper Role. `connect-workers-to-server`
owns Member token issuance. `add-message-delivery` owns the recorded
guidance key and named arguments. `add-localized-messages` owns the
`azami-i18n` catalog and Worker rendering. The lifecycle passes its recorded
communication tag to those consumers.

### Seating and authority

Only an authenticated Operator can create the first Run of a Formation.
The current coordinator Member of an active Run may start another Run of
the same Formation for the same Operator. The server derives the owning
Operator from the source Run, compares the registered Formation identity
in its repository scope, and checks that the caller still occupies its
coordinator Role in the transaction that creates the new Run. The
coordinator's authority does not extend to unrelated Formations or
Operators.

An existing Run's Operator and current coordinator Member can change its
seating or end it. The Operator uses their own client credentials through
the CLI or picker. Member token issuance and pane-to-session verification
are defined by `connect-workers-to-server`. Lifecycle authorization consumes
that verified identity. Initial seating does not authenticate a future
coordinator.

Record whether an Event's actual actor was an Operator or a coordinator
Member. Preserve the batch actor if the command changes the coordinator
seat, even when an Operator performs the change. Each seating command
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
other Roles. Write `run_started_with_communication` and the associated
`member_seated_with_actor` Events as one command. All new seating
writes use the tagged actor, including additions to an existing Run.
When a shipper Role is configured, include `shipper_role_declared` in
the same command. Replay reads legacy `run_started` without a stored tag. The server assigns the Run and Member identifiers once.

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
Resolve the open work under its applicable closure rule or complete an
explicit same-Role handover before preparing a new plan. This keeps open work tied to its approved
Role and preserves closed history and earlier attribution after a move.
The same-Role transfer keeps its separate rules for Assignment handover.

For a new command, validate each proposed placement against the
server's `connect-workers-to-server` projection. Compare the observed
revision for the target Node, pane, and session to the current binding.
The application passes the target-binding check into the Ledger write.
A stale, missing, or changed target makes the command ineligible.
Vacating a Role has no placement target. A matching authorized retry
returns the stored outcome without reading live observations again.
The server's seating update handler supplies the check by comparing
the confirmed revision to the current Worker binding. The application
and Ledger also support initial seating with the same precondition.
The server handler for Run start remains pending.

Use an opaque seating-plan revision derived from the last seating Event
and the last open-Assignment set change for each Member affected by the
plan. The sets contain Assignment IDs, so reports, acknowledgments, and
work changes for Members outside the plan leave the revision unchanged.
A set that changes and later returns to its previous contents still
advances the revision. Compare it inside the write transaction and return
the updated revision on a mismatch for refresh and confirmation.

Authorize and validate all entries before committing any of them. Emit
Role changes in Formation Role order, using the source Role for a reseat. Record each transfer's handovers
immediately after its transfer Event in Assignment ID order. Preserve the
caller's authority at the start of the batch for every entry, even when
the batch changes the coordinator Role's occupant. Replay stages withdrawals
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
committed plan's base revision from the Run prefix before the first
Event of that plan and the same affected Members. Use the same command-result transaction for start and apply,
and launch downstream work only after it commits.

### Candidate decisions and Assignment closure

Evaluate the fixed candidate and target ref against repository-owned
policy. Only repository rules determine review requirements by change type.
Decisions on policy exceptions record the applicable evidence and reasoning.
Coordinator decisions cannot waive review required by the repository.

A clear failure records `candidate_declined` automatically and returns the
candidate to its Member for rework. Inconclusive evidence holds the candidate
until it can be evaluated. A policy exception goes to the coordinator when
the rules cannot decide it. In v0.0.2, the coordinator explicitly accepts
each passing Candidate. After v0.0.2, `shipping.automatic` controls who
accepts the Candidate:

| Effective setting | Acceptance and handoff |
| --- | --- |
| On | The server records `candidate_accepted` with the policy evaluator as actor, then dispatches the authorized candidate to the effective shipper Role. |
| Off | The coordinator explicitly accepts each passing candidate and is recorded as its actor. |

Acceptance records the authorization identity, Candidate identity and fixed
revisions, repository, and target ref. Automatic acceptance and
handoff grant no automatic merge or push. Those operations have their own
configuration in a later release.

A deployment-level lock can constrain the server's effective
`shipping.automatic` setting through `azami-config`. A local lock constrains
only that person's CLI and picker actions. A local configuration cannot
enable or disable automatic acceptance on the server.

A Formation file may specify `shipper = "<role id>"` at its TOML root.
When present it references a declared Role. The declaration identifies
the integration Role. If omitted, the Run's coordinator Role receives
the handoff. If a declared shipper Role is vacant, keep the authorized
handoff pending for that Role and notify the coordinator. It resumes
when an eligible Member is seated. Candidate authorization records the
fixed target ref and remains separate from integration facts.

In v0.0.2 the server verifies integration outcomes and writes
`integration_landed` for a verified landing or `integration_stopped` for a
verified terminal stop. It records the authorizing candidate and target
ref with either fact. Landing requires Git ancestry of the candidate head
at the configured integration tip in the same repository. Repositories
using azami integration in v0.0.2 must use fast-forward or merge commits
that preserve the candidate head. Squash and rebase integration belong
to a later shipping release. A queue report or patch-equivalence check
alone does not establish landing.
ADR 0008 names the verified Assignment closure fact `assignment_closed`.
The ledger encodes this fact as `assignment_closed_after_landing` to
preserve the existing Member-attributed v1 codec. The new Event's
`causation_id` references the verified `integration_landed` for the same
Assignment and candidate. It records the Assignment and the landing's
integration verifier actor. Both Events may commit together. Keep the
existing `assignment_closed` payload with the coordinator's Member ID in
`by` for acceptance of an Assignment without a code candidate. For an already integrated candidate the server
records its verified Git evidence without inventing past authorization.

The coordinator may withdraw outstanding integration authorization through
`integration_withdrawn`. Record the relevant authorization and actor.
A withdrawal blocks further integration under that authorization and
counts as a terminal integration disposition for ending a Run once no
action is in flight. A terminal stop or an effective withdrawal returns
the open Assignment to its Member for rework once the integration has
no action in flight. Keep the original candidate and target binding as
history. Evaluate any revised candidate under repository policy and
require fresh acceptance before acting under a new authorization. The
Assignment remains open until verified landing provides closure evidence.

The lifecycle consumes policy evaluations and Git evidence; the repository
owns its rules and integration workflow. The modified reporting and closure requirement replaces the Phase 1
closure rules for v0.0.2. It also replaces the patch-equivalence alternative
for closing already integrated Assignments in the architecture guide.
The guide's separate cleanup rule remains applicable to cleanup.

### Run completion

Completion records a terminal Run even if Roles are still occupied. It ends
their active authority and leaves prior seating visible in history.
The coordinator resolves all open Assignments and waits for a confirmed
terminal disposition of each pending integration, including integrations
tracked by an external queue. A blocked or unknown integration stays
unresolved until a landing, stop, or effective withdrawal is recorded. The Run end command
does not modify repository refs or cancel an integration. Serialize its
prerequisite check with Assignment changes and integration admission.

### Event format and compatibility

| Event | Recorded facts | Replay effect |
| --- | --- | --- |
| `run_started_with_communication` | Start facts, owning Operator, resolved `communication_tag`, lifecycle actor and coordinator source Run when applicable | Create the Run with a recorded communication tag. |
| `seating_plan_applied` | Lifecycle actor | Attribute the committed seating batch. |
| `member_seated_with_actor` | Lifecycle actor in the envelope and the existing seat facts in the payload | Seat a Member during Run start or an addition to an existing Run. |
| `member_unseated` | Lifecycle actor, Role, outgoing Member | Vacate the Role. |
| `member_transferred` | Lifecycle actor, Role, outgoing Member, successor Member and session identity | Replace the occupant and transfer Role authority. |
| `member_reseated` | Lifecycle actor, Member, source Role, destination Role | Move the same Member and session within the Run. |
| `assignment_handed_over` | Existing handover fields | Assign the named open Assignment to the successor. |
| `shipper_role_declared` | Declared Role | Recover the optional integration Role for the Run. |
| `candidate_accepted` | Policy evaluator or coordinator actor, Candidate identity and fixed revisions, repository, target ref, authorization identity, policy or exception evidence | Authorize the candidate for the target ref. |
| `candidate_declined` | Policy evaluator or coordinator actor, candidate, reason and evidence | Return the candidate for rework. |
| `integration_landed` | Integration verifier actor, candidate, repository, target ref, observed tip, Git ancestry evidence, authorization reference when present | Record verified landing. |
| `integration_stopped` | Integration verifier actor, candidate, repository, target ref, reason code, verified stop evidence, authorization reference | Record a terminal integration stop. |
| `integration_withdrawn` | Coordinator actor, authorization reference | End the authorization and record withdrawal. |
| `assignment_closed` | Existing closure payload with the coordinator Member in `by` | Replay historical closures and close non-code work on coordinator acceptance. |
| `assignment_closed_after_landing` | Assignment, integration verifier actor, envelope causation reference | Close code work on verified landing for the same Assignment and candidate. |
| `assignment_handed_over_by_operator` | Operator actor, Assignment, successor Member | Record explicit handover during an Operator's transfer. |
| `run_ended` | Lifecycle actor | Mark the Run ended and expire its active seating authority. |

The common Event envelope defined by ADR 0004 carries the Run ID,
sequence, time, command ID, causation, and actor. Run start, Run end,
and new seating Events store the tagged `actor` in this envelope.
Other new Events that record an actor use the same envelope field.

| Actor object | Use |
| --- | --- |
| `{"kind":"operator","operator_id":"…"}` | An authenticated Operator performs a lifecycle operation. |
| `{"kind":"member","member_id":"…","role_id":"…","session_id":"…"}` | An authenticated coordinator Member performs a lifecycle operation or makes a candidate decision. |
| `{"kind":"policy_evaluator"}` | The server records an automatic candidate decision under repository policy. |
| `{"kind":"integration_verifier"}` | The server records an integration outcome it verified. |

The server derives the actor from the authenticated caller or its own
operation. It records the same actor on `seating_plan_applied` and its
new seating Events, using the Member, Role, and agent session from the
binding verified before any seat changes. The start envelope and every
`member_seated_with_actor` envelope share the same authenticated actor.
Replay reads historical `member_seated` Events with their original
envelope and payload. The new kind starts at schema version 1 and is
subject to the same compatibility activation as other new kinds. A coordinator start also records `source_run_id` in the payload. Actor
objects carry durable provenance. Credentials stay outside the ledger.
Historical Member provenance keeps its original representation. An
Operator's identity never fills a v1 Member field.

Keep payload contracts independent of Rust names. The
`run_started_with_communication` Event's version-1 payload contains
`start` with the frozen existing start facts, `operator_id` with the
owning Operator, `communication_tag` with the resolved repository language
tag. The envelope records the authenticated caller. Ownership and
attribution remain distinct when a coordinator launches the Run. A Run
has one start Event. Replay restores that tag without consulting current
configuration or synthesizing a tag for older records. The `run_ended`
envelope identifies the Run, actor, and recorded time.

A seating-plan batch starts with `seating_plan_applied`. A transfer
records its replacement followed by explicit handovers. A coordinator's
handover retains the existing Event shape. An Operator's handover records
`assignment_handed_over_by_operator` so the audit trail identifies the
actual caller. Replay exposes only the complete committed projection and
rejects incomplete seating or transfer batches.

Schema version is per Event kind. Each new kind starts at
`schema_version = 1`. Existing kinds keep their codecs and bytes, and
replay preserves earlier seating and closure semantics. For new code
closure, validate that the envelope's causation reference identifies the
earlier landing for the same Run, Assignment, candidate, and verifier.
Readers fail closed on
an unsupported kind or payload version.

A server advertises the Event kinds and versions its generation can read
in the deployment registry. Activate a new write kind automatically as a
registry data change once every active server advertises support. Server
admission and activation share the registry's consistency boundary so an
incompatible server cannot join while the kind is active. Missing or
unverified capability information keeps the kind inactive. No schema
migration or manual stop of compatible writers is required for this
activation. Existing writes can continue while a new kind is inactive.

### Report content

Keep `assignment_reported` version 1 readable as metadata with no body.
Version 2 preserves the same lifecycle facts and adds the SHA-256 digest
of the submitted UTF-8 text. The ledger sequence references the separate
content row. The Event and the content row commit in the same SQLite
transaction. Report text is limited to 64 KiB and checked by the existing
ledger credential detector before a new write. A rejected write leaves
neither row behind.

The content row carries the report retention class and redaction state.
Removing the content leaves the Event and its digest in place. Rebuild
the Run from Event facts alone, and return absent content for legacy or
expired reports. A retry compares the original digest even after content
has expired and does not restore an expired body.

Reader capability registration activates the
`(assignment_reported, 2)` pair only when all live readers can decode it.
Readers that predate the registry fail with the ledger's typed unsupported
version error if they encounter a version 2 Event.

### Command and error behavior

Validate authorization and command intent before creating a new outcome.
For an authorized retry, use the persisted result and its original
sequence range even if the Run has since ended. Returning a historical
outcome does not restore authority or trigger another delivery. Compare
the operation, authenticated actor, source Run when applicable, expected
identities, and explicit handover set before returning a remembered
result. For a Member, intent includes the Member and Role. A session
change alone does not change the intent after the caller authenticates
as the same Member in the same Role. A session explicitly named as a
command target remains part of the intent.

Map stable typed outcomes to CLI failure reports with the same values in
human-readable and JSON modes. Distinguish lifecycle conflicts from
permission failures, invalid arguments, and runtime failures. The
shared client retains exit 15 for rejected Member tokens and its
transport exit mappings. The operation contract leaves CLI command spelling to the implementation,
which supplies concrete next commands in each report.

| Failure code | Exit | Retry safe | Next action |
| --- | ---: | --- | --- |
| `run_actor_required` | 6 | No | Authenticate as the Operator. For an existing Run or an authorized follow-on start, use its Operator or current coordinator Member. |
| `role_occupant_changed`, `handover_set_changed` | 5 | No | Inspect seating and open Assignments before submitting a new intent. |
| `member_has_open_assignments`, `coordinator_role_required` | 5 | No | Close or explicitly hand over open work, or transfer the coordinator Role. |
| `seating_plan_conflict` | 5 | No | Refresh seating and correct the indicated conflict. |
| `seating_plan_stale` | 5 | No | Refresh Run state and confirm a new plan. |
| `invalid_arguments` | 2 | No | Correct the indicated entry or plan shape and inspect command help. |
| `target_session_ineligible` | 5 | No | Inspect session availability and select an eligible destination. |
| `run_has_open_assignments`, `run_has_unresolved_integrations` | 5 | No | Inspect pending work and wait for or resolve the terminal disposition. |
| `run_not_found` | 5 | No | Verify the Run ID and configured server origin. |
| `run_ended` | 5 | No | Inspect Run history or start a new Run. |
| `ledger_command_conflict` | 5 | No | Inspect the recorded result and use a fresh command ID for new intent. |
| `ledger_event_kind_unavailable` | 5 | No | Inspect server capability readiness and retry after activation. |


## Verification and latency

Exercise the domain transitions and command handlers separately, then run
SQLite integration scenarios with real transactions. Cover stale occupants
and handover sets, lost responses, interrupted writes, replay of old and new Event kinds,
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
it. For a single host and a warmed SQLite ledger with up to 1,000
Events per Run, use provisional p95 targets of 250 ms for start, removal,
transfer, reseat, or applying a plan of up to 20 Role changes; 250 ms for
ending a Run; and 100 ms for replaying a committed command result.
Use 150 ms p95 for SQLite write-lock hold time. Measure the Git verifier
separately with a local repository, with an initial 500 ms p95 target for
ancestry verification through recorded closure. Record the p50 and p99
alongside p95, including slower or contended fixtures. CI checks
functional invariants and fixture integrity. Run timing measurements on
a controlled host before release, without noisy shared-CI latency gates.

Keep the record, safe fixtures, and publishable raw outputs in
`docs/experiments/formation/`. Record each resulting adoption decision in
its own file under `docs/experiments/decisions/`.


### v0.0.2 acceptance on one host

Run a SQLite-backed server and Worker on one host with actual coordinator
and Member terminal panes. Exercise the native Claude Code and Codex text
delivery paths separately. For each, restart the server after the Worker
hands off the Assignment and before the server records the final Receipt.
Keep the Worker available to return its original evidence after reconnect.
Compare the recorded and observed inputs. Pass when the original Run,
Assignment, and Delivery identities survive and the Member receives the
Assignment once.

Propose an expected-session precondition for Herdr's text delivery. If the
host cannot guarantee the binding for the chosen text path, hold the
Delivery, make its path and hold reason visible, and notify the
coordinator. Verify that fallback on the same host with an incapable path
fixture. The hold must issue no terminal input.

### Later acceptance across three Nodes

Keep the formal three-Node acceptance Run described in the
[Phase 1 lifecycle specification](../establish-formation-run-lifecycle/specs/formation-run-lifecycle/spec.md#requirement-demonstrate-the-phase-1-lifecycle-across-three-nodes)
for a later release. Its distinct Nodes, connected sessions, and
end-to-end evidence remain part of that separate acceptance Run.
