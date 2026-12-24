# Verify native Codex launches

## Why

A Codex terminal with its own App Server can be busy while the shared
daemon sees its thread as unloaded. Sending to the shared queue can leave
a Message pending until the active turn ends.

## What Changes

- Let the Worker observe and address an explicitly resumed Codex thread
  launched by Azami in an ordinary terminal.
- Use the existing dedicated App Server and verified direct Message and
  Receipt routes. Preserve plugin-managed targets where the plugin owns
  the observation.
- Keep the existing Server and Ledger contracts.

## Capabilities

### Modified Capabilities

- `direct-delivery`: Use the verified dedicated Codex listener independent
  of a terminal plugin.
