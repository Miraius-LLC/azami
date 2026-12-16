# Design

## Context

The verified coordinator can [rebind another Member](../rebind-member-session/design.md).
If the coordinator's own binding changes, that operation has no
authorized Member caller. This can occur after a session change during
Remote Control or after an agent restart. Preserve the logical
coordinator identity and change just its verified placement.

Enrolled create permits a narrow Worker action to create a new Team
after verifying its enrollment and vacant initial targets. A Worker
observation of a new process in an old target supplies location and
session evidence. It does not prove that the new process inherits the
old coordinator's authority over existing Tasks and private Messages.
See `apps/server/src/run_commands.rs:301–329,370–398` and
`packages/storage/src/ledger.rs:1015–1060`.

## Authority and workflow

Use a separate change because this moves the Team's highest Member
authority. Reuse the rebind writer, placement Event and target
confirmation rather than adding a second write path. Enable a narrow
owner recovery intent on the same CLI verb:

```sh
azami member rebind MEMBER TARGET --team TEAM-ID --operator
```

The owning Operator first reads the existing authorized picker view and
selects the coordinator's verified new session. If the Team ID is
unknown, `azami team list --operator` supplies IDs for Teams the
Operator owns. The picker shows the
immutable Team ID, coordinator Member and Role, old placement and
candidate's Node, TargetId, optional display label and short session
identity. It discloses that the new session will receive management
authority and access to the same Member's unexpired private Messages.
It produces the exact confirmation reference required by the command.
The explicit write is the confirmation, with no extra approval step.
Use the existing Operator authentication flow and omit credentials from
the command text and output.

The operator form targets the active Team's recorded coordinator only.
It requires the same enrolled Node and opaque TargetId, a current
complete observation of a verified different session, and evidence
that the old binding is no longer current. Missing session evidence,
an unavailable Worker or a Node enrolled under a new identity cannot
establish continuity. If the owner needs to move to a different target,
the existing seating flow can establish a new coordinator under its
own rules. This recovery does not offer automatic discovery by label or
a destructive fallback.

The existing seated Member form remains unchanged. A lost coordinator
calling without `--operator` gets guidance to ask the owner to recover
the seat. An ordinary Member, another Operator and a Worker credential
cannot request or preview this recovery. A CLI refusal does not switch
credentials. A future self-recovery proposal would need a proof granted
by the old verified coordinator before loss and bound to the expected
placement and new live context at consumption. This change issues no
such credential. The urgent route uses the existing owning Operator.

## Commit and retire the correct placement

Pin the same tuple as ordinary rebind. It contains the Team, Member,
old placement Event, target, verified new binding and its revision.
At the shared writer, recheck the owning Operator, active Team,
recorded coordinator, Worker registration and the exact current
observations. Keep the shared observation guard through COMMIT or
rollback, including synchronous disconnect visibility. A subsequent
read may not substitute a new tuple for what was confirmed.

Install one new placement for the same Member and Role. Keep Task
IDs, Reports and private Message endpoints. Current Member command
proofs check the new placement Event and binding. An old proof
cannot read or write, and an old session that comes back cannot
obtain a fresh Prepare for its retired placement. Keep old Delivery
admissions and Receipts in their own histories. If the operator
loses the response, use the original Command ID and the existing
read-only outcome inspection, with current owner authorization.
The confirmation never mints a Member credential.

## Preserve pending Message notices

The seat change is authoritative even when no native route is
ready. Preserve the original Message body, ID, Team and Member.
The existing notice scan looks up a Delivery pinned to the earlier
binding. It cannot deliver that ID to the new session simply because
the logical recipient stays the same. See
`packages/storage/src/ledger/message_notices.rs:304–328,411–506`
and `domain/formation/src/run.rs:1547–1551`.

The companion probe observed a changed recipient session with the
original placement still recorded. Both Message write and same-ID
lookup reported a recorded Message and a pending notice. The Ledger
had no offer reservation because the old binding check stopped the
scanner before the Worker saw the notice. Use this as the recovery
fixture. Pending output alone is insufficient evidence for replay.
Confirm the prior admission state in the writer.

In the rebind write, fence the old notice and carry an eligible
pending body-free pointer forward to a new Delivery ID for the exact
replacement, correlated with the original notice and same Message.
Use the existing notice queue slot and original deadline. Require the
original notice to be unexpired, the Message body still available,
and durable evidence in the writer that the old notice had no
input admission. A prior offer without admission can be fenced.
Admission to the old notice and carrying it forward compete under
the same writer. If admission wins, the original outcome stays
with the old Delivery and the rebind cannot send it again.

The existing scanner, binding check, input admission and native
Receipt route send the replacement when ready. Preserve its old
notice history and original five-minute deadline. Repeated recovery, restart
or scanning can schedule only the single current attempt. An expired
or capacity-skipped notice, a notice with accepted or uncertain input,
or an ended Team supplies no replacement notice. A late Receipt stays
on its original Delivery. No Task, cancellation notice or private body
is copied or sent by this notice-specific rule. Existing Task
recovery follows the common rebind rules. The result points the new
coordinator to `azami message read` for retained Messages even when
there is no recoverable notice.

The companion held-notice work separates committed Message storage
from current notice state in the sender's receipt and read-only
Command ID lookup. Preserve the `notice_state` detail and
`notice_status` summary. A binding mismatch, missing observation or
retry can explain a hold. Those live reasons cannot prove that earlier
input was never admitted. Terminal and uncertain outcomes retain
precedence over live observations.

While the original placement remains current in the Ledger, recovery
of its original binding follows the ordinary retry rules with the
original Delivery ID. Only the explicit owner recovery write can
retire the original notice and schedule a replacement for the new
binding. Once that write commits, seeing the retired binding again
cannot reoffer its old notice. A read-only lookup reports the current notice without
changing its destination or creating a retry. Keep raw recipient
binding details out of the receipt. Preserve the remaining capacity,
expiry and retry bounds. Confirm these two cases independently against
the companion held-notice results before implementing the integration.

## Terminal-independent contract

Use the existing WorkerHost target, session and observation contracts.
The seat write does not examine a Herdr pane ID, name, or command.
A provider must expose a stable target for that terminal instance and
verify the current runtime binding. Binding verification ties CLI
context and native routing to the enrolled local Worker and the live
target. A process name, TTY path, PID, a UUID from the environment,
or a startup hook alone is insufficient.

An implementation for a host without Herdr must supply the existing
Worker observation and local caller-resolution steps without Herdr
configuration, socket or environment. The replacement then uses
current session verification, Member entry and native Receipt
handling as usual. Test both Claude Code and Codex with independent
provider observations. The local context proof must identify the
caller as part of the current observed target before Prepare. Reuse a
verified runtime report or provider query rather than accepting a
caller-supplied environment value. If Remote Control or a fresh Codex session
cannot supply current proof through that provider, leave the seat
unverified rather than assuming the visible conversation is current.
This proposal does not assert that the shipped Herdr-dependent CLI
can already seat from a plain terminal, or add a strict runtime lock
around live clear and resume.
