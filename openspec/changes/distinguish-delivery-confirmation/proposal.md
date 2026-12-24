# Distinguish delivery confirmation from an unknown outcome

## Why

A sender can receive an unknown-outcome notice while the Worker is still
checking the original Message. A Task can show the same warning before its
first Receipt has had a chance to arrive.

## What Changes

- Show confirmation pending during read-only reconciliation of a Message.
- Notify the sender once when reconciliation ends without evidence or the
  existing retention deadline is reached.
- Show that admitted Task input is awaiting confirmation until its Receipt
  arrives or the existing expiry process settles it.

## Capabilities

### Modified Capabilities

- `message-delivery`
- `task-list`

## Impact

Sender-facing Message reads, Task delivery summaries, and their guidance.
The delivery protocol, durable input fence, and deadlines stay the same.
