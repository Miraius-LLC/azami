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
`waiting`, `handed_off`, `started`, or `withdrawn`. The Server resolves the Member's current window
when it sends, so reseating a Member redirects waiting items.

When a Worker connects, or a Member's window appears or changes, the Server
sends the waiting rows for that window, oldest first. If several panes report the
same window, the change that restores a unique match wakes its waiting rows,
even when the surviving pane's observation is unchanged. The Worker submits
one item at a time per window, and different windows proceed independently. While
the window exists, the Worker keeps retrying an item that failed, with a short
growing delay. The failure does not hold back later items for that window.

Canceling a Task withdraws its unsent row in the same transaction. A
cancellation is delivered only when the Task was already handed off.

## Outcomes

- **Handed off**: the native route accepted the whole input, or the terminal
  host wrote and submitted it. Later items do not wait for more evidence. When
  a prompt hook reports the turn, the row becomes `started`. If the agent
  supports that hook and its window closes before the turn starts, the row
  returns to `waiting`.
- **Not handed off**: the row stays `waiting`. The write receipt says so when
  the recipient is already unreachable. Otherwise the Server tells the sender
  once, with the reason, through the same path. That notice is a delivery row
  too, so it also waits for its recipient. It does not create another notice.
- **Unknown**: the connection ended before an outcome arrived. The Server
  sends the item again when the Worker returns.

An unknown outcome can cause a duplicate. Each input carries a short delivery
reference so the recipient can recognize one. A duplicate costs less than a
Message that never arrives.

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

## Sending and replying

The same effort applies before an item is recorded. A temporarily missing
observation must not refuse a read, Message, or Report. A conversation that
received an item in the Member's window must be able to reply and report from
that window. The seat therefore follows the window. The design of that check is
reviewed separately because it changes who can act as a Member.
