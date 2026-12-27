# Design

## Context

The CLI currently reads `HERDR_PANE_ID` for local Member context, and the
bundled Worker activates the Herdr provider
(`apps/azami/src/main.rs:1905–1918,2322–2338` at `cab8bced`). The Worker
host contract already supplies target observations and native identities
and sockets (`packages/plugin/src/worker.rs:49–93`). Seat bindings
already carry Node, opaque target and session IDs
(`domain/formation/src/run/seating.rs:30–60`).

Research at `3356ea34:docs/research/agent-exit-clear.md` verified actual
child exit, fresh startup and Claude's pre-turn startup hook. It did not
establish a safe stop for a live interactive child, automatic registration
in a Herdr plugin split, or end-to-end seating. The need reviews at
`c7ead6b6` and `137f6b2f` converge on an opt-in Azami parent and a
terminal adapter boundary.

## Goals / Non-Goals

**Goals:** Keep direct interactive input and the same terminal across a
local exit and an explicit fresh restart. Seat the verified replacement
through the ordinary Worker observation and Transfer path.

**Non-Goals:** Exit by remote signal, process adoption, a terminal proxy,
automatic Task handover, transcript deletion, native clear of a live
process, resume, Codex, and compact.

## Decisions

### 1. Run the same parent in every host

Use `azami agent create claude` as the opt-in local launcher. It owns one
child at a time, waits on that child, and provides its controlling TTY and
foreground job control. It preserves the user's cwd and normal Claude
configuration. The child takes the foreground while running; the parent
restores the terminal and reports that it is waiting after exit. The
parent emits state and never reads the composer's contents. Startup uses
a fixed Claude invocation with the selected UUID and a launch-scoped
reporting hook supplied at invocation. Leave the person's existing hook
files and settings intact. No new background service or terminal library
is part of the design.

Herdr's manifest opens the parent as the command of an ordinary split or
tab. It can show the left-open terminal or the current state. The plugin
action owns layout and display. The Worker's existing Herdr provider
continues to supply ordinary observations for seating and Delivery.
`agent start` writes shell input, `pane close` destroys the terminal, and
`release-agent` releases lifecycle metadata. The managed path does not
need those operations. A `report-agent-session` display update cannot
make a launch eligible.

### 2. Prove startup and require ordinary seating

The parent can launch locally with no terminal adapter or enrolled Worker.
Before handing the foreground to Claude, the executable supplies the
active adapter's target or derives the ordinary target from the launcher's
foreground controlling terminal. Keep that target through both child
launches. Use the same relay request fields and verify the actual child
through the Worker's existing observation of that target.
In a restart it accepts a claim only for the exact child it owned and
waited for. Verify the new child process generation and the chosen native
UUID using the launch-scoped Claude `SessionStart` report with source
`startup`. Tie the report to that child using a one-use private exchange.
Missing, late, or different evidence leaves the replacement unseated.
Launch evidence proves startup only. It cannot make a Member credential
or authorize native input. The launcher sends lifecycle evidence to the
enrolled Worker's same-user local socket. The Worker pins the peer PID
and kernel process generation. It checks that the reported launch is
still a direct child of that peer and that the host identifies that
process as foreground for the same observed native identity. An exit
report must refer to the recorded child generation after it has ended.
An ordinary terminal is no longer observed when it has no agent. The
Worker reports the exit only after the same launcher regains foreground
ownership of that terminal. The Server can claim with no current target
entry only from that authenticated exit, in the same Worker connection
generation and for the reserved target and old conversation. The next
child still needs a current ordinary observation before seating.
The Worker binds this local connection to a Server stream. When reopening
the stream it restores the last verified Running report accepted on that
same local connection, using the current Worker generation. This restores
the launch before an exit report can be processed, even if the child
exited while the Server was unavailable. Closing the local connection
drops the stream. A cancelled frame exchange closes the local socket.
If the Worker itself is replaced, the parent leaves managed waiting and
directs the coordinator to inspect the original Command ID.
The writer checks the live stream before claim and Transfer. A disconnect
observed before the final check prevents the change. A response lost after
that check leaves an outcome to inspect by the original Command ID.

Before transfer, the enrolled Worker must independently observe the
replacement as the current, eligible target using the ordinary host
provider. Match the verified child and selected session to the current
Node, target, session and observation revision. Reuse ordinary seat
validation and the seating writer's current coordinator, Worker, old
placement and work checks. An ordinary terminal uses its native Worker
observation. An adapter supplies its observation through composition.
An environment without a current verified observation supports local launch.
Leave the child unseated when the eligible binding cannot be verified.

A successful Transfer installs one new Member with the same Role and a
new placement Event. Retire the previous placement irrevocably. Retain
the old binding and Delivery as evidence without publishing them as
current or transferring them to the replacement. Old proofs must fail
both Member operations and any new Prepare from a returned old UUID.
The same UUID can be reported as runtime metadata after a human resume
but must never restore the retired Azami seat or make it a destination
for another input to an old Delivery.

### 3. Keep the existing Member and Delivery path

Once seated, the replacement uses the existing Worker observation,
Member Prepare and Execute, and native Delivery path. Preserve existing
current-binding checks, `binding_changed` handling, input admission and
Receipt reconciliation. An absent or changed observation withholds
authority; existing Input and Receipt evidence retains its original
placement. The restart path does not issue an additional proof, set up a
second submission route or replay old input.

These checks do not serialize a live Claude clear or resume with enqueue
or Ledger COMMIT. The [disposable Claude Code 2.1.348 probe](../../../../docs/research/claude-managed-admission-probe.md)
observed the same socket accepting its original UUID after a resume.
The dedicated managed authority for strict ordering remains disabled on
that build. Reopen that work only when a real supported runtime can
attest a non-reusable current attachment and conditionally admit input
and Member Execute against it. Prove both orderings, lost COMMIT response
and runtime or Worker disconnect on the live TUI. A switch that wins
must leave zero input in either session and zero stale writes. An Execute
that wins must settle at commit or rollback, or be fenced against any
future commit before the switch can proceed. A deadline or disconnect
alone cannot release the guard or prove an outcome. The user's manual
switch must remain bounded. These are reopen criteria for the dedicated
path, separate from this after-exit Transfer.

### 4. Store one restart reservation in the Server

`azami member move MEMBER --fresh` selects the Team from a verified
coordinator seat. Use `--team` only to disambiguate. Its help says it opens
a new conversation after the person has exited Claude. The target is a
different current Member with no open Tasks or unsettled Delivery input.
The command does not repair an externally replaced session or recover
seats after machine reboot. A successful restart places a new Member in
the same Role through existing Transfer with an empty Task handover.

Allocate the Command ID before the first network request and expose it
even when a reply is lost. Use shared Prepare and Execute for reservation
and result inspection, and bind the command to the caller's current
placement. A fresh reservation is a write. A lost reply requires
read-only inspection of the original Command ID. Recheck the prepared
observation and consume its proof after inserting the tentative record,
before committing the writer transaction. Persist one Server reservation with that ID,
pinning Team, coordinator placement, target placement, Worker, parent,
exited launch and successor UUID. The reservation, claim, invalidation,
and seating commit use the same writer fence as Task and Delivery
admission. No write or late RPC can recreate a retired reservation.
Enforce one active reservation for the old placement Event under the
writer fence. An expired, unclaimed reservation can close when live
evidence supports a fresh request. A claim permanently consumes
permission to spawn from that parent and exited launch. A competing
request with a different ID must lose before persisting an independent
reservation or hold. One exited launch can authorize at most one spawn.
The parent consumes at most one live authorization for its exact exited
child. A delayed start message must claim the reservation before spawning.

| Server phase | Transition and admission rules |
| --- | --- |
| Reserved | While prerequisites are current, hold new Task and Delivery input for the old placement. A claim rechecks the original coordinator, active Team, Worker enrollment, unchanged target placement and live parent with observed child exit. A competing write that commits before reservation is evaluated as existing work or input. |
| Closed before claim | Coordinator replacement, target placement edit, Team end, Node revocation, parent loss or expiration closes the unclaimed reservation and releases its hold in the writer transaction. A later claim is refused. Only current, normally eligible placements can receive new work. |
| Claimed | Exactly one claim commits before spawn. Keep the hold while the placement is current and the operation is unresolved. The same ID can observe the outcome but cannot grant another spawn. A worker or Server disconnect alone is no proof the child did not start. |
| Closed after claim | Recheck authority and placement at seating. Coordinator replacement cancels authority to transfer, and retains the hold on an otherwise current old placement until definitive no-start, a validated unseated disposition, or its explicit retirement. A target placement edit, Team end or Node revocation closes the pending transfer and retires its hold without re-enabling old input. Parent loss closes permission to transfer and holds any still-current old placement pending inspection or deliberate retirement. Preserve uncertain start evidence in every case. A child known to have started without current authority is shown as unseated and returned to the person. |
| Seated | Compare current coordinator and Worker authority, expected old placement, verified launch and current ordinary provider binding. Apply existing open-Task and unresolved-input checks and commit one empty-handover Role Transfer. Record the result and close the reservation in that same transaction. New Delivery requires ordinary native readiness. |

If closure wins before claim, send no start. If claim wins, a child may
exist after authority changes; it cannot be seated through that claim.
Do not kill it or start again. If a claimed no-start is definitively
confirmed, close it and remove the hold. The current coordinator can
inspect the pending or terminal outcome for their Team, including after
replacing the original coordinator. An original coordinator who has lost
that authority and a coordinator of a different Team cannot inspect it.
Use `azami member move MEMBER --fresh --command-id ID --team TEAM` for
read-only inspection. Supplying the original Command ID selects lookup and
cannot dispatch a new launch. For a
blocking uncertain outcome, the current coordinator can use existing
seating controls to retire the old placement, after the usual Task and
input checks. That retires the hold without classifying the old start or
Delivery as never sent. If the seating reply is lost, inspect the original
Command ID. If input may have been sent, inspect its original Receipt
evidence. Disconnect or expiry proves neither non-submission nor a failed
commit. No automatic resend uses either event as its trigger.

### 5. Report the last verified phase

Return the exact target, the Command ID sent even when reservation is
unconfirmed, and the last verified phase in text and JSON. Direct an
unconfirmed reservation to read-only inspection of that exact ID.
Use the existing failure classification
and the concrete next action. Keep startup secrets, argv and draft
contents out of CLI output and logs.

| Situation | Diagnosis and next action |
| --- | --- |
| Child remains alive | “Claude Code is still running in this Member's terminal. Save or finish your work and exit Claude Code, then request fresh restart again.” |
| Parent or launch proof unavailable | “Azami cannot verify this managed terminal. Inspect the terminal and check `azami worker status` before changing its seat.” |
| Work or input unresolved | “The previous seat still has work or unresolved input. Inspect the Team and resolve that work or Delivery before restarting.” |
| Replacement started, seat unchanged | “Claude Code started, but Azami could not verify the replacement seat. Check `azami team show` for the selected Team and inspect the terminal.” |
| Outcome unknown | Report the same Command ID and provide an authorized observation-only check of it. A retry cannot send another launch or Delivery. |
| Transfer committed | Return Team, old and new Member IDs and Role, and whether native Delivery is ready. |

## Risks / Trade-offs

- A parent has to hand the foreground to its child and reclaim it correctly.
  Verify exit status, Ctrl-C, resize, terminal restoration and cleanup against
  a real host. Publish support only for hosts tested.
- Claude startup and normal Worker observations have different contracts.
  Verify their agreement at Transfer and exercise the ordinary Delivery
  and Receipt path before publishing support.
- A child may remain visible after authorization or the parent disappears.
  Leave this terminal under local human control. Keep pending or uncertain
  outcome evidence and never adopt the surviving process.

## Migration Plan

The launcher is opt-in. Existing seats and Worker's Herdr integration keep
their path. Roll out the Server and Worker support before enabling the
launcher entry in Herdr. Use the existing Role transfer record and transaction guarantees.
Persist the restart reservation with an explicit migration policy and
preserve the meaning of historical Events and Delivery evidence. When removing a trial build,
finish or inspect pending outcomes first. A previous build cannot infer
restart authorization or startup proof from pane metadata.
