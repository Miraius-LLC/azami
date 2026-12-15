## Why

A reachable default Herdr socket can belong to a different session from
the pane installing the Worker. The installation succeeds, but Member
commands cannot verify the seat from that pane.

## What Changes

- Explain how to compare the selected Herdr socket with the intended
  session when the Member observation is missing.
- Verify the invoking pane before registering a Worker that would use
  the implicit default socket.
- Document how to select a named session and correct a saved socket.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `member-identity`: Guide missing Member observations.
- `service-autostart`: Verify the pane for implicit socket selection.

## Impact

Member diagnostics, managed Worker setup on macOS and Linux, and the
getting-started guide.
