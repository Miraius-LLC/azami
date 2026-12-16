# Design

## Context

`member move` changes the Role while preserving its verified binding.
Role transfer installs a different Member and can hand over Tasks. The
current CLI cannot replace only the session binding. A Delivery captures
its original destination for Receipt evidence. Existing automatic
recovery links attempts for one Message and only retries the same
destination (`domain/formation/src/run/recovery.rs:39–199`).

## Goals and boundaries

Recover after local clear, exit and relaunch, or machine reboot while
preserving the Member, Role and work. The current coordinator confirms
the replacement. Process control and recovering the coordinator's own
lost seat are outside this change. Operator credentials confer no
authority for this command.

## Confirm a specific old and new placement

Use `azami member rebind MEMBER TARGET [--team TEAM]`. The coordinator's
existing picker read displays the Team, Member, Role, old placement,
and the candidate Node, target, optional label and short session
identifier. It supplies an opaque `TARGET` reference for the confirmed
tuple: immutable Team ID, Member ID, old placement Event, and exact
replacement Node, TargetId, session and binding revision. Display which
Member identity the new session will receive, including access to that
Member's unexpired private Messages. The read displays no Message body.
The coordinator passes the reference explicitly as the confirmation.
A shortened display identifier, label, or pane ID alone cannot substitute
for it. Keep the existing Member-facing `pane list` projection narrow:
it does not disclose binding revisions or mint references.
(`apps/server/src/run_commands.rs:489–504,659–680`.)

Require current complete observation on the same enrolled Node. A
snapshot proving the old target absent, or showing a different verified
session at the old target, can establish loss of the old binding. A
present target with missing session identity, stale or incomplete
snapshot, disconnect, or pending session is unknown and cannot
establish absence. The coordinator can explicitly select a new target
when reboot changes the target ID. The provider contract remains
`WorkerHost`'s opaque `TargetId` and session observation. A provider
does not have to supply a label. The first end-to-end host can be Herdr.
(`packages/plugin/src/worker.rs:55–65,138–156`.)

## Hold the final observation through COMMIT

Bind the confirmation to the submitted Member and selected Team. Under
the existing Ledger writer, verify that the Team is active, the caller
still holds the current coordinator placement, the Node registration
is active in the same transaction, and the Member's current placement
Event is the one confirmed. Check that the target can be seated under
the existing vacancy rules. A fresh request with changed observations
needs a new picker read and confirmation. Do not take a new old Event,
reinterpret a label, or replace an expected binding revision in place.

Use the enrolled-create lock order. Enter the Ledger writer, then
acquire the shared create-observation guard for the final live check
of both bindings, completeness, Worker connection generation and
replacement binding revision. Keep that guard alive through COMMIT
or rollback. Updating the observation projection or replacing its
connection uses the exclusive side. Avoid terminal or remote I/O
while holding it. Validate enrollment in the writer even if the
in-memory projection still shows the revoked Worker.
(`apps/server/src/run_commands.rs:301–329,1134–1149`,
`packages/storage/src/ledger.rs:1017–1060`.)

Record a versioned placement change for the same Member and Role.
Record the confirmed binding revision for audit and bind command proofs
to the committed placement Event and current Worker observation.
Teach placement Event lookup about the new transition. Member reads,
writes, and private Message reads check the current placement and
binding. Use the new Event and freshly verified revision instead of
the native session value alone. In an A→B→A sequence, returning to A
cannot restore its earlier authority. An explicit rebind to a currently
verified A creates a new Event and accepts only proof for that placement.
Record the Command ID with the exact tuple and return a committed
result only after checking current caller authority. Never resubmit
the mutation on inspection. Keep the same authorized Message sender
and recipient endpoint and expiry rules after rebind.
(`packages/storage/src/ledger/member_entry.rs:255–267,387–400`,
`packages/storage/src/ledger/messages.rs:1253–1281`.)

## Cross to a new destination within the existing Delivery lineage

Keep the Task ID, assignee, generation, reports and status. Use the
existing Message root and the current Delivery head. Only the explicit
rebind transition may register one successor with a changed destination.
Reuse the existing predecessor/successor, Message, Task generation,
and recovery proof checks. Bind the new edge to the confirmed placement
Event. It cannot create a second root or retry a historical head. The
usual readiness check and same-destination continuation still apply
to the resulting head, including a successor deferred for capacity.

In the seat replacement transaction, close new input for the old
offers and classify the current lineage before linking any successor.
Use the same writer fence for old input admission, cancellation and
successor registration. Closing an old offer to new input is distinct
from marking its outcome deferred; existing admitted input can still
carry unresolved evidence. Before the successor can take input,
recheck the lineage and all prior attempts, the exact current
placement, open Task and generation, and any Report that arrived
since registration. A previous attempt that already obtained admission
cannot coexist with a replacement unless there is definitive
non-submission for that exact admission.

| Prior outcome evidence | Disposition at rebind |
| --- | --- |
| One unambiguous lineage, with recorded definitive non-submission tied to each original admission being replaced, no Receipt, and no progress or result for the assignment | Link one new Delivery ID for the same Message and Task to the confirmed placement. Dispatch only after native readiness and the input checks. Same-ID replay returns the same successor. |
| Old offer fenced before admission, no admission or no reliable lineage, or only `binding_changed` or expiry is known | Close old offers to new input. Keep the Task in `azami task list` for inspection and continuation. Do not create a new Delivery root or successor on this evidence. |
| SessionMismatch, accepted input, unresolved outcome, abandonment, or a Member Report | Keep prior work and Delivery evidence attached to the original attempt. Show the Task with its prior state, and direct unresolved input to the existing Receipt and Operator workflow. Do not resend. |

For an unresolved admitted attempt, accept genuine late Receipt evidence
only for its original Delivery. Require the existing enrolled Worker
connection checks and the original admission, session and correlation.
A Worker reconnect does not make an otherwise genuine old Receipt
ineligible, or relax these checks. If evidence contradicts a recorded
definitive non-submission, retain the existing rejection and diagnosis.
A late Receipt cannot acknowledge a successor, reopen old input, or
authorize any resend. Leave cancellation and private Message notices
outside the replacement-registration path.
(`domain/formation/src/run.rs:1153–1167,1328–1360`,
`apps/server/src/workers.rs:1404–1444`.)

## Rollout

Use versioned Ledger reader admission for the placement and cross-binding
lineage changes. Preserve the meaning of earlier Events and retained
Delivery evidence. Do not rewrite older histories or add another queue.
The managed fresh-launch proposal remains independent.
