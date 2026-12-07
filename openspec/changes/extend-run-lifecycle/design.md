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
| `assignment_handed_over` | Existing handover fields | Assign the named open Assignment to the successor. |
| `run_ended` | Acting coordinator | Mark the Run ended and expire its active seating authority. |

The shared envelope carries Run, sequence, time, command ID, and actor
provenance. Session identity is an opaque reference. Each transfer stores
the replacement Event first, then explicit handovers in the same command
transaction. Replay applies that ordered batch and exposes its committed
result. In a coordinator transfer, the handovers belong to the original
coordinator's authorization at the batch start. Preserve that actor in
each Event. Verify authority and the resulting projection at command
boundaries. An incomplete transfer batch is invalid history.

Keep existing payload bytes and decoders for schema v1, including
`assignment_handed_over`. Give all three new Event kinds frozen schema v2
payloads. Continue writing the existing v1 Event kinds with their original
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
| `target_session_ineligible` | 5 | No | Inspect session availability and select an eligible destination. |
| `run_has_open_assignments`, `run_has_unresolved_integrations` | 5 | No | Inspect pending work and wait for or resolve the terminal disposition. |
| `run_ended` | 5 | No | Inspect Run history or start a new Run. |
| `ledger_command_conflict` | 5 | No | Inspect the recorded result and use a fresh command ID for new intent. |
| `ledger_migration_required` | 5 | No | Run the explicit migration with the same server configuration. |
