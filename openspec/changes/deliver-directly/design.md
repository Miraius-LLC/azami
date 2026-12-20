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
