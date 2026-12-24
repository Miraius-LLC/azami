# Proposal

## Why

A Claude Code window in Herdr can appear twice in Picker when its live socket is outside the default directory. The ordinary terminal observer verifies the registered socket, while the Herdr-backed observation lacks the process evidence needed to reconcile its row.

## What Changes

- Verify a Claude Code socket named in its current process registration when the default socket is absent.
- Show one Picker row for a window when both observations verify the same live foreground process and conversation. Keep the established window address when it has already been selected.
- Require the same foreground and socket-peer checks for custom paths. Keep the existing handling for missing or conflicting evidence.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `herdr-formation-picker` covers verified Claude Code windows whose socket is outside the default directory.

## Impact

The Worker qualifies Claude Code observations using the existing registration and Unix socket checks. Herdr continues to provide terminal observations. Additional Claude configuration directory discovery is verified separately.
