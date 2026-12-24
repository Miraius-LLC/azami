## Why

An owned Windows pane appears without its Herdr label in Azami. Selecting the pane by label therefore fails even when its launch has been verified.

## What Changes

- Publish the label of a verified Windows pane through the existing window observation.
- Refresh the label while the launch is live so a rename or clear is reflected in the same pane entry.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `herdr-formation-picker` preserves the labels of eligible Windows panes.

## Impact

The bundled Herdr adapter reads the label from the authenticated terminal. The existing owned launch and seating checks remain the source of authority.
