# Design

## Context

The verified coordinator can [rebind another Member](../2026-12-27-rebind-member-session/design.md).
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

Use the owner-only recovery intent for issuing the picker confirmation
reference, executing recovery and reconciling the original Command ID.
At each entry point verify that the authenticated Operator currently owns
the Team. The general Seat authorization also grants access to a seated
coordinator and therefore cannot authorize any of these three operations.

The operator form targets the active Team's recorded coordinator only.
It requires the same enrolled Node and opaque TargetId, a current
complete observation of a verified different session, and evidence
that the old binding is no longer current. Missing session evidence,
an unavailable Worker or a Node enrolled under a new identity cannot
establish continuity. If the owner needs to move to a different target,
the existing seating flow can establish a new coordinator under its
own rules. This recovery does not offer automatic discovery by label or
a destructive fallback.

The existing seated Member form restores another Member. The explicit
owner intent here requires the current owning Operator. An ordinary
Member, another Operator and a Worker credential cannot request,
preview or reconcile that intent. A CLI refusal does not switch
credentials. The separate [same-pane reconnect design](../2026-12-21-reconnect-member-seat/design.md)
defines the narrow evidence under which a replacement conversation can
recover itself. When that evidence is unavailable, the owning Operator
uses the command described here.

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

## Carry forward the current pending Message notice

The seat change is authoritative even when no native route is
ready. Preserve the original Message body, ID, Team and Member.
The existing notice scan looks up a Delivery pinned to the earlier
binding. It cannot deliver that ID to the new session simply because
the logical recipient stays the same. See
`packages/storage/src/ledger/message_notices.rs:304–328,411–506`
and `domain/formation/src/run.rs:1547–1551`.

The notice projection has one row per Message write Command ID. Normal
registration creates that row, and sweep can suppress it once its
Delivery no longer matches the recorded placement. In the shared
rebind writer, identify the eligible rows **before changing the
placement**. For each row, resolve the Delivery ID it currently points
to against the still-current old placement and the same logical
recipient. Require a pending row, an unelapsed deadline by the database
clock, a retained Message body and durable evidence that the current
Delivery has no input admission. Each earlier handoff has already fenced
its predecessor before admission. A reserved offer can be fenced if it
has no admission.

In that same transaction, fence the old Delivery against new offers and
admission, append a fresh body-free Delivery for the verified new binding
linked to its predecessor, and update just the Delivery reference on the
existing notice row. The update must still match the Message Command ID,
old Delivery ID and pending row. Commit this with the placement change.
Preserve the row's original deadline and capacity slot, and carry the
remaining attempt budget and retry schedule forward. Keep old Events
and evidence. Ordinary notice registration is not used for a handoff.
A scan that saw a prior pointer may still present an old offer.
Reservation and admission must recheck the pointer and fence under
the shared writer. If admission wins first, the notice stays with that
Delivery. Sweep can only see the old placement with its old pointer or
the new placement with the committed pointer for an eligible notice.

The existing scanner, binding check, input admission and native
Receipt route send the replacement when ready. Preserve its old
notice history and original five-minute deadline. In an A→B→C recovery,
each write considers the current pointer. If B has no admission, delayed
offers for A or B cannot gain admission and C can receive at most one
input for that Message. If A or B has admission, no successor is issued.
On a lost COMMIT reply, inspect the original rebind Command ID with
current owner authority. Placement and notice handoffs share its
durable outcome. Inspection does not repeat the write.
An expired or capacity-skipped notice, a notice with accepted or uncertain input,
or an ended Team supplies no replacement notice. A late Receipt stays
on its original Delivery. No Task, cancellation notice or private body
is copied or sent by this notice-specific rule. Existing Task
recovery follows the common rebind rules. The result tells the
coordinator to run `azami message read` from the restored Member seat
for retained Messages even when there is no recoverable notice.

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
binding details out of the receipt. The companion held-notice probe
(`7f79ee1e`) observed a recorded Message with a pending notice and no
offer during a binding mismatch. On SQLite and PostgreSQL, restoring
the original binding before expiry reoffered the same Delivery ID and
reached a test socket. Without a Receipt its outcome stayed uncertain.
With a different binding, the original offer stayed blocked. This
evidence covers the ordinary path. The explicit handoff needs its own
verification.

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

### Remote Control acceptance

Before shipping, switch a real Claude Code session with
`/remote-control` in an isolated, eligible environment. Capture the
same enrolled Node, opaque target and foreground process (including
its process generation) before and after, and distinguish the newly
current local Claude session ID from a remote-control identifier.
Verify that the Operator picker sees the fresh, routable observation
and that the owner can rebind the same Member to it. Then Execute a
normal Member command and get one matching native Receipt on that
binding. A simulated session replacement or Codex fixture covers a
separate test.

[The native mismatch investigation](../../../../docs/research/native-session-mismatch.md)
found a Herdr observation that disagreed with the Claude registry
record for the same foreground process. If the real switch leaves
the observation stale, correct the source at the Worker/provider
observation boundary and publish the ordinary revised binding.
Check runtime-owned native session evidence against the live foreground
process and native route. The picker, caller binding and native input
must agree on that observation. If the provider cannot verify the new
session, or current sources disagree, refuse the seat and native input.
Tell the Operator to wait for the Worker to verify the current
session, then refresh the picker. The contract stays provider-neutral
and the first real Remote Control trial can use Herdr.

An isolated macOS probe with Claude Code 2.1.348 and an empty
configuration exited with code 1 for `claude remote-control`, which
required sign-in. In the real TUI on a disposable PTY, with a synthetic
API key and a loopback API stub, `/remote-control` reported that it
needed a Claude subscription. The probe saw one startup session, an
unchanged native socket and zero requests to the model stub. Neither
probe changed the session. Worker observation of the new ID and the
subsequent Execute and Receipt remain unverified.
[Claude Code Remote Control requirements](https://code.claude.com/docs/en/remote-control#requirements).

#### Manual release check

Use a disposable Team, Ledger and Worker with the candidate build and
an eligible Claude Code account. Install its native Receipt hooks using the
[Claude Code setup](../../../../docs/architecture/agent-and-shell-integration.md#delivery-receipt-hooks).
Give the coordinator one open test Task or retained Message. Record the
Team ID, coordinator Member and Role, enrolled Node, opaque target,
foreground process ID and start identity, and the verified local session.
Keep the fixture transcript and Ledger available for read-only inspection.

1. In the coordinator's Claude Code terminal, use `/remote-control`.
   Complete the account-side connection without restarting the terminal or
   Worker. Confirm the foreground process and its start identity are
   unchanged. Compare the current runtime-owned local session with the
   Operator picker; the Remote Control connection identifier is separate.
2. Run `azami member rebind MEMBER --team TEAM-ID --operator` from the
   owner's terminal. Require the same Node and target and a verified,
   different local session. If the picker lacks matching current evidence,
   stop before submitting. Wait for verification and refresh the picker.
   Record the provider discrepancy if it persists.
3. Run the selected command with a recorded `--command-id`. The result
   must keep the Team, coordinator Member and Role. If the reply is lost,
   use the same command without TARGET to look up that Command ID.
4. From the recovered coordinator's terminal, run
   `azami task list --team TEAM-ID` and confirm a successful Member
   Prepare and Execute on the restored placement. From another seated
   Member, send one synthetic Message with
   `azami message write coordinator --team TEAM-ID`. Capture the sender's
   Message and Command IDs. Confirm one native turn and one matching
   native turn-start Receipt for its Delivery in the fixture Ledger.
   Match the Delivery's Node, target and session to the new binding.
   Check the previous binding for zero copies of that input.
5. Record the candidate version, both binding observations, the recovered
   Member result, the correlated Delivery and Receipt IDs, and the input
   counts. Keep credentials, account details and private content out of
   release evidence. If the local session does not change, the check
   does not exercise recovery and remains open.


## Start a separate Team from a replaced source window

Reuse enrolled Team creation. The CLI may use its pinned Worker binding when
the old Member credential is refused. The picker and the Ledger writer
treat only that source pane as vacant when its verified current conversation
differs from every existing seat there and a complete observation establishes
that their recorded windows are gone. Independent launches cannot conceal a
terminal window. Verify the source and target revision under the existing
observation guard. Leave the old seats and their work in the original Team.

A pane number can be reused by another provider instance. Where the existing
reconnect proof cannot identify the original seat, direct the caller to the
owning Operator or current coordinator for an authorized rebind.
