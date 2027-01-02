# Hold input before a full receiver drops it

## Why

Claude Code accepts peer input on its session socket even when it cannot
keep it. It holds 50 unread inputs and limits how quickly one sender can add
more, then drops the rest. The socket write still succeeds, so Azami recorded
each dropped Message as handed off. A coordinator that left a question open
lost every Message past the limit. The senders learned of it only when the
process ended, in one burst of start-unconfirmed notices.

## What Changes

- Keep Messages, Reports, and notices waiting while their receiver has little
  room, and hand them off as it reads.
- Let Tasks and cancellations pass waiting Messages, up to a higher limit.
- Tell the sender when the recipient's unread input is what a Message or Task waits for.
- Keep a lost start Receipt from holding later input forever.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `direct-delivery` limits how much unread input Azami hands to one process.

## Impact

Changes Server dispatch and the Claude Code runtime definition. Uses the
existing Ledger schema and commands. Waiting input keeps the existing waiting
status, with one new reason code, `receiver_at_capacity`. Codex and Antigravity delivery is unchanged.
