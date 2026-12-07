# Proposal

## Why

Starting a Formation in Herdr and changing its active Run both require a
clear view of the available panes and the people or agents already using them.
A keyboard-first picker makes those decisions visible and gives destructive
Run actions their own confirmation.

## What Changes

- Add a Formation picker to the bundled Herdr plugin for starting a Run
  and for adding, removing, or changing the seating of panes in a running Run.
- Use arrow keys to select panes and roles and Enter to apply the draft.
- Observe agents and pane activity through Herdr's structured API, show
  the freshness of those observations, and show when a Delivery is held
  because the host cannot guarantee the intended session at send time.
  Show account names only as optional, verified context.
- Present destructive Run actions separately and confirm them explicitly.
- Use the shared localization from `add-localized-messages` for English
  and Japanese picker text.

## Dependencies

Implement this picker after `extend-run-lifecycle` provides a command
that starts a Run with its initial seating, a command that applies a
confirmed seating draft including explicit moves within the same Run,
and a command that ends a Run. Each of the two
draft commands commits its Events and saved outcome in one transaction
and supports retries with the same command ID and intent. The picker
also requires the public localization and message APIs proposed in
`add-localized-messages` and the
`add-message-delivery` contract for guarded sends and held or unconfirmed
outcomes.

## Capabilities

### New Capabilities

- `herdr-formation-picker` provides the keyboard-driven Herdr interface for
  starting a Run and managing the seating of an active Run.

### Modified Capabilities

None.

## Impact

The bundled plugin declares Herdr workspace and pane actions that open
a Herdr-managed terminal popup for the Formation picker.
The picker uses the shared localization and message packages through their
public APIs and submits changes through the server's Formation Run
interface. The server remains responsible for validating permissions,
seating, and Run transitions. See
[Agent and shell integration](../../../docs/architecture/agent-and-shell-integration.md)
and the [Run lifecycle specification](../establish-formation-run-lifecycle/specs/formation-run-lifecycle/spec.md).
