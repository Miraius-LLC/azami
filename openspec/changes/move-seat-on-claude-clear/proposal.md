# Proposal

## Why

An ordinary Claude Code terminal can finish `/clear` and expose its new
Session ID while its Azami seat still points at the previous conversation.
Messages sent at that point are held or reported undelivered until the seat
moves, even though the same Claude launch still owns the window.

## What Changes

- Move eligible seats when the Worker verifies the end and start of one
  foreground Claude Code `/clear`, before any prompt in the new session.
- Support plain terminals and qualified plugin panes with the same
  continuation claim. Keep the existing prompt-based rules for other moves.
- Qualify clear transitions independently of unmarked prompt classification.
  Require a real-provider check before enabling a Claude version for clear.
- Retain the existing placement and Delivery checks through the move.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `continuation-seat-claim`: Admit a verified same-launch clear before a
  destination prompt or transcript and preserve the delivery boundary.

## Impact

Claude hook intake and Worker observation, the continuation request and
existing Server writer, and qualification of stock Claude Code on macOS and
Linux. The plan adds no new command, public RPC, or Ledger event version.
