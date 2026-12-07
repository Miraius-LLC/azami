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
- Read Worker observations from the server client and show pane activity
  and observation freshness. Submit the revision of each affected
  observation binding with the confirmed seating draft.
- Use Herdr pane labels and the Formation name and Run start time for
  operator-facing context.
- Add a separate, explicitly confirmed disband action after the initial
  start, seating, and observation flow.
- Use the shared localization from `add-localized-messages` for English
  and Japanese picker text.

## Dependencies

Implement this picker after `extend-run-lifecycle` provides a command
that starts a Run with its initial seating and a command that applies a
confirmed seating draft including explicit moves within the same Run.
Each command commits its Events and saved outcome in one transaction
and supports retries with the same command ID and intent. The initial
picker reads the Worker observation projection defined by
`connect-workers-to-server` through `add-server-client` and uses the
public localization API from `add-localized-messages`. The separate
disband action uses the Run end contract from `extend-run-lifecycle`.
Delivery outcome display follows `add-message-delivery` as later work.
The picker uses the Operator and coordinator authorization rules from the
Run lifecycle contract and applies the user's local configuration locks.

## Capabilities

### New Capabilities

- `herdr-formation-picker` provides the keyboard-driven Herdr interface for
  starting a Run and managing the seating of an active Run.

### Modified Capabilities

None.

## Impact

The bundled plugin declares Herdr workspace and pane actions that open
a Herdr-managed terminal popup for the Formation picker.
The picker uses the shared localization API and the server client for
observation reads and confirmed Run operations. The server remains responsible for validating permissions,
seating, and Run transitions. See
[Agent and shell integration](../../../docs/architecture/agent-and-shell-integration.md)
and the [Run lifecycle specification](../establish-formation-run-lifecycle/specs/formation-run-lifecycle/spec.md).
