# Proposal

## Why

Starting a Team from Herdr requires matching Formation Roles to ready agent
panes. A keyboard-driven popup lets the Operator review the whole initial
seating before submitting it and inspect the resulting Team in the same place.

## What Changes

- Open one centered Herdr popup with three internal tabs. Picker reads one
  local Formation TOML file, takes the required Team name and confirms one
  atomic creation with the initial seats. Teams lists authorized active
  Teams by name and inspects one selected Team. Settings shows effective
  public settings and where to fix them.
- Publish one first-install path through keyless launch and the first
  Team. Users can choose a launch key. Document Auto Title coexistence
  separately.
- Require one protected pending record with complete, credential-free
  retry input before dispatch. Inspect it under the original authority
  after a popup closes or the outcome is uncertain.
- Reuse the shared client, authorized Team reads, `ReadPickerView` and
  the shared localization and configuration APIs. The server continues to
  own authority, binding verification and committed outcomes.
- Defer changes to existing Teams, Settings edits and code authentication,
  and automatic pane naming.

## Dependencies

Ship Team naming before this popup so creation can require a name and
the directory supplies names with immutable IDs. The
[Stage 2 command table](../rename-run-to-team/design.md#stage-2-explicitly-deferred)
owns its CLI placement. Use the existing
[Team lifecycle](../establish-formation-run-lifecycle/specs/formation-run-lifecycle/spec.md),
[Worker observation](../connect-workers-to-server/specs/worker-connection/spec.md),
authorized directory and Team status reads.

## Capabilities

### New Capabilities

- `herdr-formation-picker` provides initial seating for a named Team, an
  authorized Team directory and detail view, and setup inspection in Herdr.

### Modified Capabilities

None.

## Impact

The Herdr host manages the popup lifecycle. Azami supplies the launcher and
the three views, with English and Japanese controls and recovery guidance.
The bundled Worker provider retains its existing observation boundary.
