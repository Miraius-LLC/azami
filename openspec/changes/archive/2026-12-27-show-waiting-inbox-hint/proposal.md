# Proposal

## Why

A Member can run Azami during a turn that cannot accept incoming input. A
queued change of instructions is invisible in the conversation until the
provider picks it up. The Member needs a way to notice and read it while
the current turn is still running.

## What Changes

- Append one localized hint to human-readable output if the verified
  Member has readable Messages still awaiting conversation input.
- Point to the existing inbox history, where the Member can read each
  Message and see the same short reference used in its later delivery.
- Keep command arguments, JSON output, and delivery state unchanged.

## Capabilities

### Modified Capabilities

- `message-delivery`: Show the waiting inbox to the verified recipient
  without changing the state of its Messages.

## Impact

The hint reuses the existing Member command response and direct-delivery
records. It requires matched Server and CLI support for one optional
response field. Worker behavior and persisted data formats are unchanged.
