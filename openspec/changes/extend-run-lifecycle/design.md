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
Replay reads legacy `run_started` without a stored tag. The server assigns
the Run and Member identifiers once. The optional Shipper declaration
and its start/replay record are tracked in
[repository shipping policy](../configure-repository-shipping-policy/tasks.md#1-wire-formation-policy-inputs).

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

### Assignment closure and Run completion

The assigned Member submits reports for the coordinator. Result-only work
closes on coordinator acceptance, with the acting Member recorded in the
existing `assignment_closed` payload. The [manual Integration design](../record-manual-integration/design.md)
owns Candidate evaluation, Shipper handoff, Git evidence, and code closure.

Completion records a terminal Run even if Roles are still occupied. It
ends their active authority and leaves prior seating visible in history.
Ordinary Run end requires closed Assignments and no unresolved Delivery
input admission. Serialize these checks with Assignment changes and new
admissions. Preserve unresolved admissions without reissuing input. The
separate Integration workflow adds its own terminal-disposition check
at the same Run end boundary.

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
| `assignment_closed` | Existing closure payload with the coordinator Member in `by` | Replay historical closures and close non-code work on coordinator acceptance. |
| `assignment_handed_over_by_operator` | Operator actor, Assignment, successor Member | Record explicit handover during an Operator's transfer. |
| `run_ended` | Lifecycle actor | Mark the Run ended and expire its active seating authority. |

The common Event envelope defined by ADR 0004 carries the Run ID,
sequence, time, command ID, causation, and actor. Run start, Run end,
and new seating Events store the tagged `actor` in this envelope.
Other new Events that record an actor use the same envelope field.

| Actor object | Use |
| --- | --- |
| `{"kind":"operator","operator_id":"…"}` | An authenticated Operator performs a lifecycle operation. |
| `{"kind":"member","member_id":"…","role_id":"…","session_id":"…"}` | An authenticated coordinator Member performs a lifecycle operation. |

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
replay preserves earlier seating and closure semantics. Readers fail
closed on an unsupported kind or payload version. The
[manual Integration design](../record-manual-integration/design.md)
defines the causation checks for code closure.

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
| `run_has_open_assignments` | 5 | No | Inspect and resolve open Assignments before ending the Run. |
| `delivery_input_unresolved` | 5 | No | Inspect the unresolved admission and resolve it through evidence or Operator abandonment after the lease and grace period. |
| `run_not_found` | 5 | No | Verify the Run ID and configured server origin. |
| `run_ended` | 5 | No | Inspect Run history or start a new Run. |
| `ledger_command_conflict` | 5 | No | Inspect the recorded result and use a fresh command ID for new intent. |
| `ledger_event_kind_unavailable` | 5 | No | Inspect server capability readiness and retry after activation. |


## Verification and latency

Exercise the domain transitions and command handlers separately, then run
SQLite integration scenarios with real transactions. Cover stale occupants
and handover sets, lost responses, interrupted writes, replay of old and new Event kinds,
a Run end racing with Delivery input admission, duplicate Roles or sessions,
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
Use 150 ms p95 for SQLite write-lock hold time. Record the p50 and p99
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

## Delivery input and Run termination

After saving the hook binding, a Worker requests one `BeginDeliveryInput`
admission for the offered Delivery, expected session, and live connection
generation. SQLite serializes the admission with Assignment closure and Run
termination. Before committing the admission, the writer checks that its
subscription is still live. Only generations that advertise support for
input admission receive new Assignment offers. A saved admission with no
outcome blocks both commands. Closing the Assignment or ending the Run
fences reservations that have no admission.

The Worker measures the lease from just before sending the request using a
clock that advances during host suspend (Linux `CLOCK_BOOTTIME`, macOS
`CLOCK_MONOTONIC_RAW`). At the connection gate, it bounds the adapter deadline
by the remaining lease. A Worker without a readable suspend-aware clock
does not request an input permit. While an offer is in flight, the Worker watches for
the end of the subscription and holds one next offer without executing it.
A closed subscription closes the gate before the current handler finishes.
If the one-slot look-ahead is full, the Worker records an additional handoff
as deferred because of Worker capacity while keeping the subscription open.
A refusal scoped to that Delivery does not interrupt other offers. The Worker
probes the subscription once after an overflow notification and closes the gate
if EOF is already ready. Otherwise it polls the current handler once so that
incoming offers cannot starve it. Generation expiry or an unknown result from a lost Delivery
RPC response can trigger a new connection without repeating that RPC. Shutdown ends the connection even
when the current Delivery has already completed during capacity reporting.
Generated capacity events share the reader codec gate with direct deferral
reports. While an old reader blocks that codec, a reservation is recorded as
deferred for Worker unavailability without sending an offer. A failure to
persist a capacity notice is propagated unless the Delivery is already
unavailable, ended, or resolved. A peer without input admission receives the
existing no-eligible-route reason because it cannot grant a compatible permit.
Mixing intermediate development builds is outside the compatibility scope.
Only handoff offers have an input gate that opens.
Reconciliation and unspecified offers cannot request admission through the
native routing path. Offers left unprocessed remain pending. Lost
replies require reconciliation without sending input or requesting another
admission. The Worker checks its declared routes in order without input before
requesting admission. An expired Delivery deadline prevents that request.
The gate checks the deadline again before calling the selected adapter. If the
deadline expires after admission, or the adapter establishes no input, the
original Worker reports the admission Event ID with
the deferral. The SQLite writer verifies the Node, generation, Delivery, and
admission, then records `delivery_input_not_sent` with the selected native
route and typed reason. The coordinator sees those details in the deferred
notice, and closure and termination can proceed. An ambiguous
outcome remains unresolved. The reader registry gates the outcome codec before
any new admission can be committed.

The Operator can record an unknown outcome with a reason after the saved
lease and the server grace period. An early request returns
`delivery_input_lease_active` with the server's earliest abandonment time.
The deployment settings are
`delivery_input_lease_ms` (default 5000) and
`delivery_input_grace_ms` (default 1000). This permits the usual closure
commands after a Worker becomes unavailable. The deadline cannot atomically
fence external pane input: a Worker or adapter may be suspended between its
last deadline check and the external side effect. A receipt recorded after
termination remains visible as late evidence and never reopens the Run.
The final coordinator can see late receipts through Run status while its
existing credential and observed binding remain valid. Member Assignment and
Report RPCs reject credentials scoped to ended Runs, including retries. An
otherwise verified Member credential receives a typed `run_ended` reason.
This reason also applies to `ListAssignmentReports` for the final coordinator.

| Path | Admission | Generation and state check | Refusal or recovery | Deterministic coverage |
| --- | --- | --- | --- | --- |
| Worker Bind and Receipt RPCs | Bind saves the session proof. Receipt saves existing evidence. | The server checks the authenticated generation before the request and again inside the SQLite writer. | `worker_delivery_connection_expired` calls for a fresh connection without a retry in the old generation. A current Worker can reconcile a saved receipt. | `expired_bind_and_receipt_reconnect_without_repeating_either_rpc`, `receipt_rpc_replays_an_existing_receipt_after_reconnect`, `generation_expiring_while_waiting_for_the_writer_cannot_save_delivery_evidence`, `an_invalid_hook_receipt_does_not_stop_the_next_receipt` |
| Worker `BeginDeliveryInput` RPC after saved Bind | Creates one permit | Server checks subscription and generation before and inside the SQLite writer. The writer verifies the reservation, Bind, and Assignment handover generation. Seating cannot transfer an Assignment while its input permit is unresolved. | An expired connection, closed Assignment, ended Run, invalid binding, or consumed permit has a classified refusal. An old reader returns `ledger_event_kind_unavailable`. | `receipt_rpc_replays_an_existing_receipt_after_reconnect`, `one_admission_blocks_closure_and_end_until_receipt`, `a_reader_without_input_support_rejects_admission_after_binding`, `input_rpc_distinguishes_assignment_closure_from_run_end`, `reassigned_delivery_cannot_admit_input_at_the_original_destination` |
| Worker native route | Consumes the acknowledged permit once | The gate checks the original Delivery, session, local deadline, and connection generation. A confirmed outcome carries the original Delivery into the receipt request. | Admission errors propagate. A known expiry with an acknowledged permit can be recorded as non-submission. A Begin attempt consumes the local admission slot. An unknown result requires reconciliation. A refused offer does not stop unrelated offers. | `an_acknowledged_admission_calls_only_the_selected_adapter_once`, `rejected_admission_never_calls_the_selected_route`, `evidence_only_and_unspecified_offers_never_request_admission_or_input`, `read_only_route_checks_follow_declaration_order`, `an_expired_route_never_requests_an_admission`, `an_expired_offer_can_be_deferred_without_an_input_admission`, `an_expired_acknowledged_permit_still_identifies_the_admission`, `an_input_permit_stays_bound_to_its_original_generation_and_session`, `interruption_and_expiry_prevent_an_adapter_start`, `a_lost_begin_response_consumes_the_local_admission_attempt`, `acknowledged_input_permit_expires_during_host_suspend`, `confirmed_receipt_uses_the_delivery_from_the_consumed_permit` |
| Definitive adapter non-submission | Resolves the original admission without another input attempt | SQLite writer verifies the original Delivery, Node, generation, and admission Event ID | Missing or mismatched admission is refused. A confirmed deferral clears the closure constraint and is visible to the coordinator. | `non_submission_reports_the_original_admission`, `deferral_rpc_requires_the_original_admission_and_replays_it_once`, `verified_non_submission_defers_once_and_releases_closure` |
| Worker reconnect | Old permits cannot authorize a new generation | Server checks the current subscription. Worker gates are scoped to the generation receiving the offer. | Stale generation is refused. Admitted input is not retried. | `an_old_subscribed_worker_cannot_reserve_assignment_input`, `an_expired_capacity_report_reconnects_without_retrying_delivery`, `a_lost_begin_response_allows_reconnect_without_retrying_admission`, `expired_bind_and_receipt_reconnect_without_repeating_either_rpc`, `an_input_permit_stays_bound_to_its_original_generation_and_session` |
| Worker look-ahead at capacity | The overflow offer never requests admission | The original generation records the overflow deferral. The subscription and queued offer stay live. | `worker_at_capacity` is visible in status and inbox. | `a_third_offer_is_deferred_without_reconnecting_or_losing_the_second`, `sustained_offers_cannot_starve_the_current_delivery`, `capacity_deferral_preserves_the_first_generation_and_is_visible`, `capacity_deferral_keeps_the_connection_on_a_delivery_refusal`, `capacity_outcome_from_reservation_rolls_back_while_an_old_reader_is_live`, `capacity_deferral_preserves_an_existing_different_outcome`, `reservation_stays_visible_without_streaming_to_a_worker_during_reader_upgrade` |
| Worker subscription EOF or shutdown | Closes the gate before the handler finishes | Connection supervisor closes the gate before polling the handler again. | An EOF triggers reconnect only if the handler has no terminal refusal. Graceful shutdown retains the subscription and heartbeat while the active Delivery handler and hook receipt RPC finish. It drains an already-started capacity report and waits for all started reports even if the heartbeat fails. It returns any report failure. | `ready_eof_closes_input_and_preserves_a_ready_terminal_refusal`, `eof_during_capacity_reporting_closes_before_polling_the_handler_again`, `eof_after_the_last_overflow_closes_the_gate_before_input_can_start`, `shutdown_during_capacity_report_ends_the_connection_after_delivery_completion`, `graceful_shutdown_drains_the_delivery_report_with_its_subscription_live`, `shutdown_keeps_heartbeat_and_drains_the_in_flight_hook_receipt`, `losing_heartbeat_during_shutdown_still_waits_for_started_reports` |
| Public `CloseAssignment` and Run end | Open without an unresolved admission | The SQLite writer checks the persisted admission. A seating transfer uses the same check without changing ownership. Once closure wins, a later admission is refused. | `DeliveryInputUnresolved` with one affected Delivery ID, `AssignmentClosed`, or `RunEnded`, according to ordering. | `a_closed_assignment_cannot_admit_its_reserved_delivery`, `one_admission_blocks_closure_and_end_until_receipt`, `late_evidence_is_read_only_and_does_not_change_command_replays`, `input_admission_requires_the_specialized_writer_and_expires_durably`, `closure_error_identifies_the_unresolved_delivery_without_changing_the_code`, `end_identifies_the_unresolved_delivery_even_when_a_newer_offer_is_pending` |
| Legacy single-event ledger append | Cannot insert an admission or end a Run directly | The writer checks each Receipt against the registered destination Node and validates seat replacement, Assignment closure, and handover when an admission exists. It preserves v1 payload writes for histories without admissions. | `InvalidCommand`, `InvalidReceiptEvidence`, or `DeliveryInputUnresolved`. | `input_admission_requires_the_specialized_writer_and_expires_durably`, `reads_and_writes_frozen_v1_payloads` |
| Public `AbandonDeliveryInput` RPC | Resolves an existing admission after expiry | The owning Operator supplies a reason. The writer uses the persisted expiry and database clock. The persisted expiry rounds up beyond the SQLite millisecond boundary. The server also waits the full recorded period on a monotonic clock. After restart it starts that wait when it first observes the persisted admission. No Worker generation is required. | `delivery_input_lease_active` with the earliest allowed time. Reconciliation can still record late evidence. | `input_admission_requires_the_specialized_writer_and_expires_durably`, `an_active_input_lease_keeps_its_code_with_or_without_a_deadline_detail`, `wall_clock_jump_cannot_expire_a_live_or_rediscovered_input_permit`, `failed_admission_commit_does_not_start_the_next_permits_lease`, `late_evidence_is_read_only_and_does_not_change_command_replays` |

Serialization with verified Integration admission remains separate from
Delivery input admission.

The native evidence reconciliation follow-up owns issuing and handling `RECONCILE` offers.
The Operator status and Member inbox CLI follow-up owns displaying routes, reasons, and receipts recorded after the Run ends.

### v0.0.3 Worker hook Receipt durability

The Worker retains a validated hook Receipt in a bounded local queue,
with one file per pending Receipt in its persistent data directory. The
Server Ledger remains authoritative. An immediate Server RPC alone
would leave a gap between reading the hook and committing the Receipt
when the connection or Worker fails. The local queue uses the existing
Receipt RPC and Ledger schema.

#### Save before sending

1. Apply the existing peer UID, complete-frame, and unique live native
   session checks before admitting a hook report to the queue. Reserve
   capacity before taking another report. The namespace belongs to the
   configured Server origin and the enrolled Node. Use the enrollment
   identity to select it and verify that identity against the
   authenticated connection before replay. Evidence without a known
   matching identity stays local.
2. Keep the original command ID, Delivery ID, source and stage, native
   session ID, token digest, and original source timestamp when present.
   Include a format version, bounded length, and checksum to detect
   corruption. The file contains no hook body, raw token, credential,
   or connection generation.
3. Serialize writes under exclusive ownership of the queue. In an
   owner-only directory, create an exclusive temporary file on the
   same filesystem. Write the complete record, sync the file, atomically
   rename it into place without replacing an existing entry, and sync
   the directory. Sync newly created directory entries in their parent
   directories. Only then make the record available to the sender.
   Queue limits cover record count and bytes. If capacity or a sync
   fails, preserve existing entries, stop taking more reports as
   needed, and surface a typed diagnostic. Apply backpressure to
   Receipt intake independently of the heartbeat.
4. Coalesce an identical pending record for the same command ID.
   A conflicting record cannot replace the original. Surface the
   conflict and isolate the conflicting evidence. A temporary file
   left before publication is not a replay candidate. If no valid
   evidence survived a process stop, the Delivery outcome stays unknown.

This is a process-restart contract. Guarantees for sudden power loss
depend on filesystem, operating system, and hardware behavior and
require separate verification.

#### Recover and settle

- Reopen the verified queue on startup. Open entries relative to the
  verified directory with `O_NOFOLLOW` and check ownership, file type,
  and size on the open descriptor before reading. Keep partial,
  corrupt, unsupported, or incorrectly owned records out of the sender.
  Report their disposition without logging their contents. A queue for
  a revoked or replaced enrollment stays isolated for Operator
  disposition and is never replayed under a different Node.
- Use the authenticated connection for the same origin and Node with
  Receipt support. Send only the saved Receipt RPC, retaining its
  original command ID and evidence. The client attaches the current
  connection generation. The saved session is the observation at
  admission to the queue. A later pane change does not rewrite it.
  The Server still verifies the Node, current generation, original
  durable Bind, and token digest.
- An identical committed command returns the original Event ID.
  A conflicting command is rejected, and a Delivery cannot record the
  same Receipt stage twice. Remove a pending file after confirming
  success and its Event ID, then sync the directory. A crash after
  Server commit and before local removal can cause another RPC with
  the same command ID and at most one Ledger Event.
- Implement task 2.3.2h first and reuse its refusal classification.
  Retain the record on timeout, disconnect, generation expiry, or a
  temporary reader-registry gate. Back off per record and allow other
  ready Receipts and heartbeats to proceed. A permanent evidence
  rejection or command conflict is visible and stops automatic replay
  of that record. If the Server definitively rejects the original
  evidence as invalid, durably mark it rejected before promoting an
  isolated, independently validated alternative for that command.
  Keep the original command ID and the alternative's own evidence.
  A timeout or ledger command conflict cannot authorize promotion.
  Bound quarantined data separately from queued Receipts.
- Recovery cannot obtain a new input permit or call the native adapter.
  Evidence accepted after termination follows the existing late Receipt
  rules. If evidence is unavailable or rejected, leave the result
  unknown where the Ledger has no other confirmed outcome.

Exercise these boundaries with Worker process termination before
publication, after publication, after Server commit with a lost reply,
and around local removal. Cover a new connection generation, a
different Node, identical and conflicting submissions, promotion after a
definitive evidence rejection, corrupt records, capacity and sync failures, reader-gate recovery with unrelated
Receipts, and late evidence after Run termination. Require at most one
Ledger Receipt for each stage and zero additional native submissions.
