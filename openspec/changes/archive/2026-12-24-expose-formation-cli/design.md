# Design

## Context

Run lifecycle owns authority and transitions. Worker pairing establishes
the local session binding. The shared client handles the server protocol.
The picker already prepares seating from observations returned by the
server. CLI operations use those same contracts.

## Goals / Non-Goals

**Goals**

- Let an authenticated Operator or Member state one intent at a time.
- Preserve actor provenance, commit evidence, and retry safety.
- Keep the operation semantics consistent across interfaces.

**Non-goals**

- Agent launch, token issuance logic, and new Message delivery routes.
- New lifecycle or Integration transitions.
- A second CLI namespace or changes to the MCP allowlist.

## Decisions

### Group lifecycle operations under Run

| Command | Intent |
| --- | --- |
| `azami task create` | Assign work with a summary, scope, and acceptance criteria. |
| `azami report` | Record progress or a result for one Assignment. |
| `azami task reports` | Read recorded progress and results for one Assignment. |
| `azami run status` | Inspect the current state of a Run. |
| `azami inbox` | Read a bounded page of incoming notices and Messages. |
| `azami pane list` | Inspect observed panes before choosing initial seating. |
| `azami run start` | Start a Run with its Formation and initial seating. |
| `azami run seat` | Apply one seating plan to an existing Run. |
| `azami run end` | End a Run subject to its lifecycle prerequisites. |

`pane list` uses the Operator's shared Client to read the picker view
without selecting or creating a Run. It displays the server's observation
and binding evidence for the Operator to inspect before choosing seats.

`task reports` uses the invoking Member's Worker-verified identity and
the shared client's existing report query. It forwards the page token and
leaves visibility and retention to the server.

Intent inputs identify work, Roles, or the desired seating. Use the
picker's observed session choices to prepare seating. Carry affected
binding revisions and the seating-plan revision internally from the
server view. A change to an affected binding, seating, or an affected
Member's open Assignments invalidates the plan without a partial write.
Standalone commands can resolve a single authorized context from the
system. If several contexts are eligible, require selection of the
intended logical Run or Assignment. Follow the [CLI organization change](../2026-12-15-organize-cli-by-noun/proposal.md)
for object groups, short agent operations, and Advanced help presentation.

### Explain pane readiness from existing observations

The v0.0.3 follow-up extends `pane list` using the existing picker response.
It adds no RPC, protocol field, credential path, or Ledger write. Reuse
pending-identity detection and guidance from
[Worker connection task 2.3.1](../2026-12-25-connect-workers-to-server/tasks.md).

Derive a per-pane seating status in this order:

| Evidence in the existing response | Status | Guidance |
| --- | --- | --- |
| Stale freshness | `stale` | Explain that current seating cannot be confirmed; inspect the intended pane and rerun `azami pane list`. |
| Current freshness, no session, and the recognized `IdentityPending` / `InteractWithAgent` pair | `identity_pending` | Reuse `cli-error-seat-identity-pending`: start the intended agent if needed, complete one turn, then refresh seating with `azami pane list`. |
| Current freshness, a nonempty session ID and binding revision, and no seating issue | `ready` | No recovery action is needed for the observed binding. |
| Any other combination, including missing or unknown evidence or an unrecognized issue | `unknown` | State that readiness and its reason cannot be determined; inspect the intended pane and rerun `azami pane list`. |

Terminal output also prints the explicit refresh command `azami pane list` for each row that needs rechecking.
The `unknown` status applies only to rows with a readable pane body; a missing pane body retains the existing protocol-incompatible failure.

A stale row must not reuse an old pending-identity hint. A missing revision
alone never establishes that the agent needs a first turn. Unknown evidence
must not be interpreted as proof of readiness or as a specific runtime
failure. The list remains a successful read when some or all rows are not
ready; a failed observation request retains the existing failure contract.
An empty response remains an empty list and does not imply an unknown pane.

Keep the existing JSON fields `node_id`, `pane_id`, `label`, `freshness`,
and `binding_revision`, including their nullability and meanings, under
`result.panes`. Add a `seating` object to each row with `status` (one of
`ready`, `identity_pending`, `stale`, `unknown`), `guidance` (English text,
or null for ready), and `next_commands` (an array containing
`azami pane list`, or an empty array for ready). These are CLI presentation
fields, not new protocol enums. Render the same classification in terminal
output with localized guidance; reuse the existing pending-identity catalog
entry in both locales and its English version in JSON. The manual action
in guidance precedes refreshing; the command alone does not resolve a
missing native session. JSON is independent of the selected display language.

Readiness describes only the observed pane binding. It does not guarantee
that a label is unique, that a proposed Role is available, that a seating
write will succeed, or that native Delivery is available. Existing selection
and server precondition checks remain authoritative. This follow-up does
not discover a Member's Run or change Operator authentication diagnostics.

### Authenticate the actual actor

An Operator uses their Client credential. A Member uses a short-lived
Member token issued through the Worker contract for the verified local
pane and session. Pass the credential to the shared client without
accepting a caller-asserted actor or falling back to another identity.
For a rejected Member token, use the client failure mapping and direct
the caller to restore the binding through the Worker and inspect Run
state. Recovery preserves the actor and submits no mutation.
Use shared configuration and protected credential storage, with the
supported non-interactive secret input kept out of argv and output.

The server verifies the credential and current authority at the
operation boundary. The Run's Operator or current coordinator Member
may change seating or end the Run. An Operator creates the first Run.
For a coordinator's follow-on start, the server derives the Formation
and owning Operator from the coordinator's active source Run. Commit
the start or seating as a complete command through the Run lifecycle.
Retain the command's authenticated actor even when it moves the
coordinator Role.

### Share operation and output contracts

Construct the same typed intent for CLI and picker callers where
they expose the same operation. They use the shared client to reach the
server. In `packages/application`, evaluate authorization and
orchestrate the transaction using the Formation domain and Ledger
ports. Surface-specific parsing and rendering stay at the edges.

Status reads the Run projection. Inbox reads the authorized recipient's
recorded notices and Messages, with continuation for additional results.
Both can recover durable state after a reconnect. Pending delivery or
missing Receipt evidence remains visible and distinct from a recorded
Assignment or progress report.

Choose the mutation command ID before dispatch. Preserve it on retries
allowed by the shared client. Inspect recorded outcomes after uncertain
dispatch without a resend guarantee. The recorded result and Delivery
evidence remain distinct in command output.

For seating, look up the command with the original selection before
resolving the current seats or pane observations. The server checks the
Run and authorized actor, then compares a digest stored atomically in
the versioned seating plan header. A recorded match returns the prior
result. A different selection conflicts. Historical headers without an
intent digest still require the original resolved plan to prove a replay.

Generate help and completion from clap. Human output uses the shared
i18n renderer and leading root `--lang` option. JSON uses the shared
English catalog for diagnostic text and keeps its fields, identifiers,
and classifications stable across display languages. Present
the registered enum code, retry safety, and next commands for each
failure. Build command guidance from typed next actions. Resolve
`ledger_command_conflict` using the Run lifecycle failure mapping in
`establish-formation-run-lifecycle`. Resolve deadline, connection, and uncertain
outcome failures using the mapping in `add-server-client`. Keep one
mapping per failure and derive both the process status and JSON
`exit_code` from it.

Follow-up for terminal inbox presentation: the renderer already escapes
conditions containing control characters. Consider sharing the Report
renderer so bidirectional formatting characters are also escaped when
they occur by themselves. Preserve each condition and its order. An
empty editable-path list
could also explicitly say that the Assignment is read-only. Both are
display proposals. The Assignment in the Ledger supplies the values
shown in the terminal and JSON. See the
[Formation CLI renderer](../../../../apps/cli/src/formation.rs).

## Risks / Trade-offs

- A valid token can refer to a seat whose authority has changed.
  Revalidate current authority and seating preconditions server-side.
- Lost responses can conceal a successful mutation. Preserve the
  command identity and expose a recorded outcome where available.
- Use the [Formation CLI measurement plan](../2026-12-28-measure-formation-workflow/tasks.md#4-measure-formation-cli-operations)
  to isolate startup, shared client calls, and Ledger operations from
  human selection and asynchronous Delivery.

### Seated Member changes

A seated coordinator prepares Member add, move, and delete on the shared
Formation connection. Prepare returns the verified Team and the picker
snapshot. The CLI resolves labels against that snapshot and submits the plan
with its revision on the same connection. Execute checks the original
placement and current observation under the Ledger writer, then applies the
existing seating, destination admission, and delivery checks. An explicit
Command ID can still look up the recorded result before resolving labels.
Operator picker operations keep their existing authority.
