## Why

A native conversation can accept a Message or Task into its input queue and exit
before reading it. The sender currently sees the handoff indefinitely without a
warning about the missing start confirmation.

## What Changes

Record one notice when the original receiving process has verifiably exited and
a matching start Receipt is still missing after a short Hook retry grace period.
Preserve the original handoff and accept matching late start evidence. A running
or unobservable process never becomes eligible solely because time has passed.

## Capabilities

### Modified Capabilities

- `direct-delivery`: Notify the sender or Task coordinator of an unconfirmed
  start after the receiving process ends.

## Impact

The Worker verifies the end of the process that accepted the input. The Ledger
settles the missing confirmation using the existing durable notice path.
