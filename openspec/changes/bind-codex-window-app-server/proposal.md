## Why

An embedded Codex window can consume queued Messages only after the active
turn. A dedicated App Server can steer an active turn and contains an App
Server crash to one window.

## What Changes

- Resolve a dedicated local endpoint from the confirmed Herdr window and
  its live foreground Codex client.
- Keep existing queue delivery for windows without a dedicated listener.
- Reuse the current outcome handling, including uncertain input recovery.

## Capabilities

### Modified Capabilities

- `message-delivery`: Select the local Codex endpoint for a Herdr window.

## Impact

The Herdr provider and Worker change. The Ledger and wire contracts stay
unchanged. Ordinary terminal seating and the default launch command are
outside this change.
