# Design

## Path

1. The Server verifies the sender, then writes the item and one delivery row
   in one transaction.
2. After the commit, the Server pushes the body to the connected Worker that
   holds the recipient's window.
3. The Worker finds the agent now running in that window and submits the body
   through its native route. If that fails, it asks the terminal host to write
   the text into the window.
4. The Worker reports one outcome. The Server updates the delivery row.

The path reads no Team history. It adds no Ledger event, scan, or lease.

## Delivery row

A row holds the delivery ID, kind, Team, recipient Member, a reference to the
stored body, a state, and the time and reason of the last outcome. The state is
`waiting` or `handed_off`. The Server resolves the Member's current window
when it sends, so reseating a Member redirects waiting items.

The current seat stores an opaque window identity. The provider supplies it
for the lifetime of the window, including changes to the conversation. A
seat without an identity uses the existing notice path until an observed
window reports the seat's recorded conversation. A new placement clears the
previous identity. A reused pane number cannot change an already established
identity. Direct offers carry the identity for a final check by the Worker.
When a matching window disappears, the Message stays waiting and the sender
receives one reason. A later seat placement can redirect the waiting Message.

When a Worker connects, or a Member's window appears or changes, the Server
sends the waiting rows for that window, oldest first. If several panes report the
same window, the change that restores a unique match wakes its waiting rows,
even when the surviving pane's observation is unchanged. The Worker submits
one item at a time per window, and different windows proceed independently. While
the window exists, the Worker keeps retrying an item that failed, with a short
growing delay. The failure does not hold back later items for that window.

The previous window may receive one input between the seat move committing
and its Worker receiving the withdrawal. The new seat still receives the
Message without waiting for that Worker's acknowledgment.

## Reports

Save the Report Event, its body, and a direct delivery to the coordinator
in one transaction. The delivery references the Event sequence and uses
the body retained under that sequence. A Report never creates a Message
record. A seating change retargets pending Reports to the current
coordinator in the same writer transaction. It invalidates old offer
references and preserves completed Reports. If an old offer has already
entered its window before withdrawal, the new coordinator still receives the
Report. A successful Report write returns after the commit independently
of the dispatch queue.

If seating changes immediately after claim, the old window can receive the
body once and the new seat still receives it.
An Outcome applies to the exact offer and the seat placement it selected,
even when a replacement uses the same window. An older Worker can report
by window alone when that window has only had one offer for the Delivery
on the connection.

A transient dispatch failure wakes a retry only after failure. The retry
backs off and ends when dispatch succeeds or the Worker disconnects.
A fresh offer reference to a previous window is eligible even if the
outcome of an earlier offer to that window was unknown.


The same reference can identify a Task or cancellation Event in a later
implementation.

Render a single header with the Task, author and Progress or Result in the
Team language. Add the close command for a Result. Older Teams without a
recorded language use the default catalog language. Send through the same
direct input path and active-turn behavior as Messages.

A running `task wait` still returns its matching Report. Its reads are
bounded and the Server cannot know whether a successful response reached
the waiting CLI or was displayed in the coordinator's conversation.
Automatic delivery continues during an explicit wait, so both channels
can show the same Report. The automatic route offers one stored delivery.

An existing Ledger on the v0.0.3 migration chain requires an explicit
upgrade to PostgreSQL 0021 or SQLite 0025. Existing delivery rows keep their Message references and
outcomes. Historical Reports do not produce new offers at upgrade.

## Outcomes

Task delivery can remain pending across a Worker reconnect. An explicit
blocking outcome records one direct coordinator notice keyed by the Task.
Storage checks and renders Task failure notices from a read snapshot, then
checks the last Event sequence under the writer before claiming or deleting
the notice. Pending Task failure notices follow the coordinator in the
seating transaction, with the former offer invalidated. A Worker replacement
reconciles an uncertain offer to the same coordinator without another input.
Temporary observation gaps, Worker downtime, and capacity limits remain
waiting outcomes.

For a newly recorded placement, the Server can keep the window identity
from the matching Worker observation. A window mark belongs to the specific
placement Event. A retried seating command does not mark older placements.

When the terminal adapter and the native Claude observer identify the same
foreground process and launch, the Worker keeps the window address it first
published across Worker replacement. A saved adapter address can use the
native route only while the process and registered conversation still match.
When the two sources disagree about the conversation, the window stays
visible without an input session. A stale adapter observation cannot renew
the native route for its previously reported conversation.
When only the adapter sees a process previously published at a native
address, the address stays visible while input waits for native proof. A
reused adapter target is resolved from its current observation.

A seat can follow a new conversation in the same verified window under the
same registered Node and OS user when the agent kind stays the same. The new
conversation needs no lineage link. A changed agent kind or a suspended job
in the terminal leaves the placement in place.

A provider session report can inherit another process's pane. The Worker
checks the session against the foreground process's own Claude socket or
unique open Codex rollout. A child agent's report cannot authorize a seat move.
If the open rollout identifies the current conversation while the report names
a different one, the Worker publishes the open rollout's identity without
authority to move the seat. A Codex process can retain several open rollouts
after an in-process conversation switch. Those files alone do not establish
which conversation is active, so the placement stays in place until the
foreground identity can be verified.
Both native terminals and terminal adapters use the same local Claude
registration, socket and peer checks. The adapter supplies the foreground
processes and its existing binding format. The CLI uses the Worker's Member
binding lookup. The terminal observation can preserve an existing placement
while a missing listener prevents input. The window check rereads the process
generation and registration before accepting the observation.

Rebind registers a successor when the predecessor was deferred before input
admission or has exact non-submission evidence after admission. A fenced offer
that never reached admission first records a v1 deferral. The existing
deferred-delivery scan checks the replacement placement before offering the
successor. Upgrade all Ledger readers to support `delivery_rebound_registered`
v2 before enabling writes of pre-admission successors. The v1 rebound event
still requires exact non-submission evidence after admission.

Initial seating, changes to seating, and rebind retain verified window
identity independently of formation notices or delivery subscriptions.
For a seat with a recorded conversation, a window ID saved from a later
observation is auxiliary evidence in the current-seat row. Replaying Events
does not reconstruct that evidence. Without a saved window ID, an authenticated
observation must match the recorded conversation before the Server can save
the window. The pane alone cannot establish a window match.

When the authenticated Worker observes a different conversation in that same
window, the Server records an ordinary Member rebind for each eligible Team.
The Ledger verifies the previous placement and saved window, and the Worker
generation and observation revision stay fixed through commit. The new
conversation can obtain the existing Member's access after commit. Returning
to an earlier conversation requires a fresh credential for the new placement.
An ended Team or an occupied destination cannot move. With missing or changed
window evidence, the existing placement stays put and outstanding undelivered
Tasks use the existing coordinator notice. Only Tasks proven to have had no input
can be offered again. A fenced offer without an input admission or a rebind
successor still waiting for its first offer provides that proof.
The existing Message claim uses the current conversation. It can offer a
waiting Message to the rebound Member when no attempt was made or a final
refusal proves that the previous attempt never submitted input. An unresolved
attempt cannot cross into the new conversation. The coordinator receives the
existing continuation notice when the moving Member has an open Task or a
waiting Message.

For owned Codex, carry the exact ended launch ID with the authenticated
current launch observation. Track the previously verified process instance
by its start identity. Relay EOF, a missing observation or an inconclusive
process query leave that launch's end unconfirmed. Inside the Ledger writer,
compare the ended launch, previous placement and saved window for each seat.
Under the Node gate, recheck the current generation, revision and unique
window on the same Node and pane. Explicit Team and Member selectors
constrain the existing placement and confer no seating authority. Use the
owned comparison and recovery mode separately from the native path. Reuse
the withdrawal and delivery wake after commit.

- **Handed off**: the native route accepted the whole input, or the terminal
  host wrote and submitted it. A prompt hook can still record that a turn
  started. A queued or steered Codex Message needs pickup evidence
  before the delivery is settled.
- **Not handed off**: the row stays `waiting`. The Server tells the sender
  once, with the reason, through the same path. A failed notice does not
  create another notice.
- **Unknown**: input may have reached the recipient. The Server can offer
  a check of the original window on a new subscription or changed observation.
  The sender can receive one unknown notice through the existing
  non-delivery path and check the current stage with `azami message list`.

When a Message is handed off or its turn starts, the Server excludes its
pending failure notice from selection and claim. The same Ledger write
marks an unoffered notice as suppressed. The Server withdraws an
outstanding notice offer so the Worker can stop before input. Delivery rows
stay in the Ledger. If a Message outcome commit loses its acknowledgement,
the Server checks the committed row against the authenticated offer before
replying. A confirmed outcome completes the offer and withdraws any
outstanding failure notice without another input or Ledger write. A
repeated confirmation of the same offer uses the same check.

For Codex, an offer whose previous submission was unconfirmed carries the
thread and the existing short delivery reference. The Worker reads that
thread's queue, history, and queue again without writing input. A matching client
message ID or delivery reference in conversation history establishes handoff.
For Messages, a queue match or an active conversation keeps the offer unresolved
without a sender notice. Reports use the same read-only reconciliation and
suppress failure notices while the original offer is under review. They do
not publish a Message list stage. Codex can dequeue the input before the prompt hook
finishes and before the user message appears in history. If the original
conversation is idle and neither queue nor history contains the Message, or the
window or endpoint can no longer be verified, the Worker reports the outcome as
unknown through the existing notice path. A matching start hook can also
confirm input from the original conversation after a Worker replacement. Only an existing, definitive
pre-input failure can follow the ordinary input retry path. A fresh
reference for a different conversation in the same window can be offered
after the prior attempt is definitively refused. The Worker keeps an offer
unresolved during one local retry and reports a definitive refusal only
after that retry stops. The Worker advertises that guarantee separately
from its ability to reconcile without input. The Server treats a refusal
without the final-refusal capability as unconfirmed because the Worker can
still retry on its own. A prior Server's stored refusal has the same
interpretation until there is positive evidence. When a seat moves away
from an outstanding direct offer, use the ordinary sender notice so the
sender can check its outcome.
Replace the Server before the Workers. The Server holds
reconciliation offers until the connected Worker advertises read-only direct
reconciliation. Initial offers remain available during the staggered
replacement. An older Server can mark a definitively unsent offer as a
retransmission, so the new Worker must use the updated Server.
When the protected Codex endpoint is unavailable, the Worker keeps the
original Delivery, window, thread, and reference without the body. An existing
Worker heartbeat can check whether that endpoint accepts connections again.
The check opens only the protected local socket and reuses the existing
heartbeat interval. After recovery, the Worker rechecks the original thread
for input evidence. An available endpoint without matching evidence leaves
the delivery unknown.

Before a returning offer enters a window's input queue and again before
writing input, the Worker checks for a saved start Receipt with the
offer's exact reference in the existing origin- and Node-scoped spool.
A saved Receipt suppresses input while the ordinary Receipt forwarding
path settles the original offer. The last check holds the pane for at most
100 ms or the remaining deadline, whichever is shorter. An unreadable Receipt
or a timed-out check releases the pane without sending input and schedules
the existing local retry for the same offer and reference. A completed check that
finds no saved Receipt leaves the existing provider recovery rules in effect.
The managed child reads the same spool without taking ownership of it.

Moving the recipient out of the window of a waiting direct Message records
the sender's notice in the same transaction as the seat change. Rebind compares
the verified window even when the placement has no projected window yet.
Closure records pending cross-Team notices in the same transaction that removes
the seats. Transport wakes the sender after commit and reconnects can pick up
the persisted notice.

## What remains checked

The Server verifies who sent the item and accepts outcomes only from the
enrolled machine that holds the window. The body size limit and the retention
budget also remain, because they bound storage.

## Windows that are working

For a direct Message, the Worker reads the newest Codex turn once with no
items. It uses the current turn ID as the `turn/steer` precondition. An idle
thread or an unavailable pre-input probe uses the queue. Tasks and other
delivery kinds use the queue. An explicit no-active-turn, turn-ID mismatch
or non-steerable refusal allows one queue submission with the same Delivery
ID. Before either write, the Worker rechecks the window and the original
deadline. A missing or unrecognized write reply stays uncertain for recovery.

A steer can overtake an earlier Azami Message already in the same window's
Codex queue. Queued input retains queue order. The Worker makes no queue
read on this submission path.

A steer acknowledgement shows that the window accepted the Message.
Codex 0.179.0 runs the installed Azami `UserPromptSubmit` hook for steered
input as well as newly queued turns. The existing hook supplies the started
receipt. A history `clientId` can corroborate that the input was recorded.
A steer acknowledgement keeps the offer unresolved while the Worker checks
for the hook or a matching history entry. If the conversation becomes idle
with no matching queue or pickup evidence, the sender receives the ordinary
unknown notice and can check the current stage before sending a new Message.

For Codex reconciliation, the Worker looks for positive pickup evidence in
recent turn summaries when the App Server supports paginated reads. It
checks the same client ID or final delivery reference used for full history.
An unmatched summary or a scan stopped at the page limit leaves input
unknown. A complete history with no match returns no pickup only when the
queue is empty on both sides and the thread is idle. A Server without
pagination still uses the bounded full-history read. The check never sends
input. Up to two history scans are allowed per offer. Incomplete evidence
ends local polling for that offer.

## Terminal fallback

The terminal host already has a `submit` entry point. The Herdr plugin
implements it with Herdr's own prompt operation. The core calls the entry point
without naming Herdr, and an environment without a terminal plugin uses native
routes alone. The text can mix with an unsent draft in the window. That is
accepted, because an undelivered Message is worse. The fallback also lets agents
without a native route take part.

## Transition

A Worker advertises direct delivery as a capability. The Server uses the
earlier path only for Workers without it. Remove the earlier path after every
Worker has been replaced.

## Open question

A Member whose conversation changed receives the item, but its seat may still
refuse a Report from the new conversation. Delivery alone does not settle that.

## Codex turn ownership and queue status

A compatible Codex TUI automatically discovers the local shared App Server
for the same profile. An embedded or separately launched server can read
persistent history and write to the shared queue without owning the live
turn. The Worker only steers a turn that its selected server exposes as
active. If the server explicitly lacks paginated turns, use the compatible
thread read within the same probe deadline. The
[Codex 0.178 App Server schema](https://github.com/openai/codex/blob/rust-v0.178.0/codex-rs/app-server-protocol/schema/json/v2/ThreadReadParams.json)
exposes no way to request just the active turn through that fallback.
A lost probe connection returns to pre-input retry. A timed-out or
oversized read uses a fresh connection for the queue, so an outstanding
read cannot interfere with the queue response. An uncertain steer remains
subject to the existing reconciliation.

Before adding to the queue, the Worker checks whether the selected App Server
reports that conversation as active. For active conversations, keep the distinct
queue acceptance route and the previous handoff stage for JSON consumers. An
idle or unverified conversation stays unconfirmed after queue
acceptance until the existing start Receipt or history confirms pickup. The
sender can ask the recipient to reopen the original conversation and check the
existing delivery before resending.

When a Unix App Server reports the exact thread as unloaded before Message
input, the Worker ends the offer without submitting. The Server keeps the
waiting row and sends a bodyless recovery check on the existing heartbeat,
with one read per window and conversation. The Worker runs the check
independently of the input queue, even when the same Message has a fresh
body offer. The `worker.codex-delivery-checks-v2` capability selects the
`codex_check` outcome field. A foreground Codex TUI may own the
conversation in a separate App Server while the shared daemon reports it
as unloaded. When the Worker verifies that foreground conversation, it
can use the shared queue and still waits for pickup evidence. If the
conversation is ready, the Server claims a fresh offer in ledger order
before the Worker attempts input. If the check confirms that the
conversation is still unloaded, the Server records the existing sender
notice once. An inconclusive check leaves the Message on hold for the
next heartbeat without issuing the notice.
The Worker leaves thread resumption to the recipient's Codex client. The
loaded-socket requirement survives reoffers and definitive pre-input failures.
The existing Message sweep registers any missing sender notice when a held
Message expires.

## Placement checks before input

Offer the body of a Report or a delivery notice only when the observed
conversation matches the current placement in the writer transaction. Apply
the same check to all native Claude offers. Use the matched session in the
offer. The Worker compares it with the selected socket's session binding on
both the ordinary terminal and Herdr routes, and rechecks the socket and
identity before writing. Explicit reseating can authorize a new conversation.

Keep ordinary Claude's TTY pane and window address stable. Its session field
identifies the registered conversation and the foreground process launch.
An older placement that identifies only the TTY cannot authorize input.

A definitive refusal before input can wait for the same window to rebind.
After one delivery budget, the existing Message sweep settles an offer still
waiting for that rebind as unconfirmed and records the sender notice once.

- The short interval between the final session check and the socket write uses the existing Claude handoff boundary. Revisit if a conversation change in that interval is observed to lose a Message.
- Replacement before the definitive refusal is committed uses the existing unknown-outcome handling because the overlap is rare. Revisit if it is observed to leave a Message waiting.
