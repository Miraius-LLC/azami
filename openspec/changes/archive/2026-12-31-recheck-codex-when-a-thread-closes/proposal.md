## Why

After returning to a seated Codex conversation, another loaded root can keep
the window unverified until the next quiet Herdr refresh. The dedicated App
Server sends a close notification when it unloads the alternate thread.

## What Changes

Keep the existing read-only watch while multiple roots prevent qualification.
Use a thread close notification to recheck the loaded conversation inventory.
Keep the existing window, listener, and input checks.

## Capabilities

### Modified Capabilities

- `message-delivery`: Recheck a verified dedicated Codex listener after a
  loaded thread closes.

## Impact

The Worker uses its existing observation subscription and App Server protocol.
