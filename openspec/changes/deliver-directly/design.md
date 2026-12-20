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
message ID or a delivery reference in user input establishes handoff. Only
complete reads of the live queue and history allow one new submission. If
the reads are inconclusive or that submission is unconfirmed, the outcome
remains unknown. A fresh Worker connection can check the same evidence.

## What remains checked

The Server verifies who sent the item and accepts outcomes only from the
enrolled machine that holds the window. The body size limit and the retention
budget also remain, because they bound storage.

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
