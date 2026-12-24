## Why

A successful Message receipt prints a full Command ID even when the Server already accepts the eight-digit lookup reference.

## What Changes

- Shorten the lookup command shown after a recorded success in terminal output.
- Preserve the original full identifiers for uncertain outcomes and JSON.

## Capabilities

### Modified Capabilities

- `message-delivery`: Shorten the terminal lookup for recorded writes.

## Impact

CLI rendering and usage guidance.
