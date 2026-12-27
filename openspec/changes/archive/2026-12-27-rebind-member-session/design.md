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
lost seat are outside this change. Ordinary Member rebind uses
coordinator authority. The
[separate coordinator recovery change](../2026-12-27-recover-coordinator-seat/design.md)
defines a narrow owning-Operator intent for a stale coordinator.

## Follow an ended ordinary-terminal conversation

The Worker keeps the last uniquely verified native Claude binding for each
conversation in memory. A different verified binding can report that
predecessor only after confirming the old process generation has ended.
The Server matches the predecessor's Node, pane and binding to a current
placement and confirms that the destination still carries the same evidence
before committing through the normal rebind writer. The history survives
recreating an observation subscription within the same Worker process.

## Confirm a specific old and new placement

Use `azami member rebind MEMBER TARGET [--team TEAM]`. The coordinator's
preview `azami member rebind MEMBER [--team TEAM]` uses the
existing picker observations. It displays the Team, Member, Role, old placement,
and the candidate Node, target, optional label and short session
identifier. It supplies an opaque `TARGET` reference for the confirmed
tuple: immutable Team ID, Member ID, old placement Event, and exact
replacement Node, TargetId, session and binding revision. Display which
Member identity the new session will receive, including access to that
Member's unexpired private Messages. The read displays no Message body.
The preview reserves a Ledger-wide unique eight-digit hexadecimal
reference for each candidate. The reservation lasts five minutes on the
database clock and binds the caller's authority and exact target. Expired
payloads are discarded in bounded batches during preview. The Ledger keeps
the used identifiers so a stale reference never selects another target.
A successful write records its Command ID against the reference for
reconciliation after expiry. Integrate the Delivery reference migrations
(SQLite 0014 and PostgreSQL 0010) before deploying the rebind reference
migrations (SQLite 0015 and PostgreSQL 0011) so recorded migration history
remains an exact prefix.

On the same Server instance, the saved observation revision must still
match. After Server replacement, the new Server must freshly verify the
same enrolled Node, pane, and exact session and acquire its current
revision. The original placement Event and the authority must still
match under the writer lock. Final verification holds the current
observation revision through COMMIT.
After a lost reply, `--reconcile` uses the immutable Team ID, original
confirmed TARGET and original Command ID. It checks the current coordinator
and returns the original result without appending any Events.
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
replacement binding revision. Once the final check has run, a detached
completion owns both the guard and the transaction through COMMIT or
rollback, including when the request disconnects. Updating the observation projection or replacing its
connection uses the exclusive side. Avoid terminal or remote I/O
while holding it. Validate enrollment in the writer even if the
in-memory projection still shows the revoked Worker.
(`apps/server/src/run_commands.rs:301–329,1134–1149`,
`packages/storage/src/ledger.rs:1017–1060`.)

This depends on fixing disconnect visibility in that shared guard.
`Subscription::drop` can currently defer registry cleanup when it
cannot acquire the observation write lock. Publish the dropped
connection generation as ineligible synchronously in the existing
Worker registry before queuing cleanup. The final guarded check must
consult that liveness even when the last lease has time left. A Drop
that precedes the final check therefore wins even if cleanup has not
started. Deferred cleanup remains generation-scoped and cannot mark a
replacement connection ineligible. Rebind adds no separate lock.
(`apps/server/src/workers/registry.rs:114–118,1333–1344`.)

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
usual readiness check reserves the rebound head's first offer. A real
deferral on that placement uses ordinary same-destination continuation.

In the seat replacement transaction, close new input for the old
offers and classify the current lineage before linking any successor.
Use the same writer fence for old input admission, cancellation and
successor registration. Derive retirement of affected offers from the
committed placement change and replay it with their original placement
identity. Ordinary recovery scans, reoffers and input admission must
exclude retired candidates permanently, including an old deferred head
with no admission when its target values match again after A→B→A.
Current-placement heads still use the usual eligibility checks.
Retirement applies to dispatch, not to reading ancestor evidence or
receiving genuine old Receipts. It does not convert an unresolved
admission into a deferral. Before the successor can take input,
recheck the lineage and all prior attempts, the exact current
placement, open Task and generation, and any Report that arrived
since registration.

Changing destination requires definitive non-submission recorded for
the current head's exact confirmed admission Event ID. For the head's ancestors,
keep the existing proof checks across the entire lineage. An ancestor
that ended safely before admission can qualify as before-admission
evidence, while an admitted ancestor must have definitive non-submission
for its own admission. A safe ancestor cannot substitute for missing
admission evidence on the head.

| Prior outcome evidence | Disposition at rebind |
| --- | --- |
| One unambiguous lineage, definitive non-submission for the head's exact admission, valid evidence for each ancestor, and no Receipt or progress/result for the assignment | Link one new Delivery ID for the same Message and Task to the confirmed placement. Dispatch only after native readiness and the input checks. Same-ID replay returns the same successor. |
| Head fenced before admission, no head admission or no reliable lineage, or only `binding_changed` or expiry is known | Retire the old offer and keep the Task in `azami task list` for inspection and continuation. Do not create a new Delivery root or successor on this evidence. |
| SessionMismatch, accepted input, unresolved outcome, abandonment, or a Member Report | Keep prior work and Delivery evidence attached to the original attempt. Show the Task with its prior state, and direct unresolved input to the existing Receipt and Operator workflow. Do not resend. |

For an unresolved admitted attempt, accept genuine late Receipt evidence
only for its original Delivery. Require the existing enrolled Worker
connection checks and the original admission, session and correlation.
A Worker reconnect does not make an otherwise genuine old Receipt
ineligible, or relax these checks. A duplicate still in the durable Worker
queue can be acknowledged from that queue. For new intake following a
successful observation with no matching session, retain the evidence with
a requirement for Server-side admission verification. Forward it only on
a connection advertising that verification. An ambiguous or unavailable
observation still fails intake. In the first rollout, a managed Worker host
probes the delivery child's local protocol and checks the same version in
its greeting. A v1 host or child continues to handle ordinary Receipts.
The host forwards admission-required Receipts only to a v2 child, and
leaves them queued while a v1 child runs. The managed host bounds ordinary
and admission-required intake separately. A full admission-required queue
does not prevent ordinary intake or replacement with a v2 child. Older
hosts leave the separate late Receipt spool in place on rollback. A
compatible host can forward those Receipts after restart using the original
Command ID. Ordinary and admission-required files can hold distinct
evidence for the same Command ID, including evidence received while a v1
child runs. Coalesce only matching evidence. Settle distinct Receipts
independently and preserve both rejection records if the Server rejects
both. Retire the v1 control shape only after the v2 rollout is complete.
If evidence contradicts a recorded
definitive non-submission, retain the existing rejection and diagnosis.
A late Receipt cannot acknowledge a successor, reopen old input, or
authorize any resend. Leave cancellation and private Message notices
outside the replacement-registration path.
(`domain/formation/src/run.rs:1153–1167,1328–1360`,
`apps/server/src/workers.rs:1404–1444`.)

## Show which work can continue

Use the existing Task and Delivery projection. A retired offer does
not appear as pending input in `azami task list`. While an old
admission remains unresolved, retain the existing Receipt inspection
and Operator guidance. The Task stays available in the Member's list.
The rebind result reports the restored seat and, for each Task that
was not resent, says so and points to `azami task list` to read it. It also
reports each newly registered successor ID as input unconfirmed at
registration and points to `azami team show` for its current status.
Report a registered successor through the existing Delivery status.
Keep retirement separate from any claim of delivery or receipt, and
reuse the existing projection without adding another status mechanism.

## Rollout

Use versioned Ledger reader admission for the placement and cross-binding
lineage changes. Preserve the meaning of earlier Events and retained
Delivery evidence. Do not rewrite older histories or add another queue.
The managed fresh-launch proposal remains independent.

## Rank the preview without changing eligibility

Rank the verified previous window first, then an exact Role label or a
previous target without a recorded window, then the opaque workspace
identities of observed seats in the selected Team. Workspace identity is
optional display context from the host plugin, scoped to the Node.
Workspace grouping and same-owner Team seat annotations match the
recorded window when available. Older seats with no window identity need
both the recorded target and the recorded session to match.
Keep an otherwise eligible window even if another Team uses it. The
vacancy rule applies within a Team, and the same window can intentionally
hold seats for different Teams. The existing reference and final checks
still govern placement.
