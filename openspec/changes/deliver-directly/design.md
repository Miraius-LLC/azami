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
sends the waiting rows for that window, oldest first. The Worker submits one
item at a time per window, and different windows proceed independently.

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
When a Report returns to the same window, an old outcome for that window
can settle the new offer because the body already reached that window.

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

The retained Ledger requires an explicit upgrade to PostgreSQL 0019 or
SQLite 0023. Existing delivery rows keep their Message references and
outcomes. Historical Reports do not produce new offers at upgrade.

## Outcomes

The Task offer path already records an input admission in the Ledger. Its
deferral writes a notice to the coordinator who issued the Task alongside its
outcome using the existing `non_delivery` row, keyed by the original Task.
Waiting for the first turn of a newly seated window remains part of normal delivery. Rebind can
reserve a successor when the predecessor was deferred before admission or has
exact non-submission evidence. These proofs remain separate in the event format
so an older reader cannot interpret the pre-admission case as a confirmed attempt.

Starting a Team, changing its seating, or rebinding a seat records its window
when the current observation verifies the seated session. This does not
depend on formation notices or on a delivery subscription. Historical seats
continue to use the existing exact-session observation path.

When the authenticated Worker observes a different conversation in that same
window, the Server records an ordinary Member rebind for each eligible Team.
The Ledger verifies the previous placement and saved window, and the Worker
generation and observation revision stay fixed through commit. The new
conversation can obtain the existing Member's access after commit. Returning
to an earlier conversation requires a fresh credential for the new placement.
An ended Team or an occupied destination cannot move. With missing or changed
window evidence, the existing placement stays put and outstanding undelivered
Tasks use the existing sender notice. Only Tasks proven to have had no input
can be offered again. A fenced offer without an input admission or a rebind
successor still waiting for its first offer provides that proof.

- **Handed off**: the native route accepted the whole input, or the terminal
  host wrote and submitted it. A prompt hook can still record that a turn
  started. The delivery does not wait for that evidence.
- **Not handed off**: the row stays `waiting`. The Server tells the sender
  once, with the reason, through the same path. A failed notice does not
  create another notice.
- **Unknown**: the connection ended before an outcome arrived. The Server
  offers the item again when the Worker returns.

For Codex, an offer whose previous submission was unconfirmed carries the
thread and the existing short delivery reference. The Worker reads that
thread's queue, history, and queue again before retrying. A matching client
message ID or a delivery reference in user input establishes handoff. Codex
can dequeue the input before the prompt hook finishes and before the user
message appears in history. A retry requires an empty live queue and idle
thread with no matching history, confirmed again after three seconds. A
matching start hook still suppresses the retry. If the reads are inconclusive
or that submission is unconfirmed, the outcome remains unknown. A fresh
Worker connection can check the same evidence.
While Codex reports work in progress, the Worker uses its existing retry
timer to read the status again without submitting input. Seeing work in
progress clears any previous idle observation.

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
A steer acknowledgement leaves the outcome unknown while the Worker
checks for the hook or a matching history entry. If the turn ends before
either records the input, the idle reconciliation rule can authorize one
queue submission with the same Delivery ID.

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
