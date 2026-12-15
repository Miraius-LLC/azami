# Proposal

## Why

Starting a Team from Herdr requires matching Formation Roles to ready agent
panes. A keyboard-driven popup lets the user review the whole initial
seating before submitting it and inspect the resulting Team in the same place.
Once the Team exists, the initial coordinator needs its identity, roster and
first step without asking the person who created it.

## What Changes

- Open one centered Herdr popup with three internal tabs. Picker reads one
  local Formation TOML file, takes the required Team name and an optional
  purpose, and confirms one
  atomic creation with the initial seats. Teams lists authorized active
  Teams by name and inspects one selected Team. Settings shows effective
  public settings and where to fix them.
- Let an already paired and joined Worker authorize a fresh Team from
  Picker or an unseated coordinator's `team create NAME` invocation.
  Keep ownership with the enrolling Operator, allow vacant panes on
  that Operator's enrolled machines, and record the creating Node and
  pane for authorized `team list` readers.
- Register one coordinator notice as part of shared Team creation whenever
  the create seats a coordinator, including `azami team create`. Deliver
  through the same native Delivery machinery used for private Message
  notices after the temporary native route recovery is integrated. Send the
  Team ID, fixed coordinator role statement and reading commands. Authorized
  Team detail shows the Team name, roster and purpose.
  Show Team creation and notice evidence separately.
- Publish one first-install path through keyless launch and the first
  Team. Users can choose a launch key. Document Auto Title coexistence
  separately.
- Require one protected pending record with complete, credential-free
  retry input before dispatch. Inspect it under the original authority
  after a popup closes or the outcome is uncertain.
- Reuse the shared client, authorized Team reads, `ReadPickerView` and
  the shared localization and configuration APIs. The server continues to
  own authority, binding verification and committed outcomes.
- Keep Settings read-only. Code authentication for other Operator
  operations, existing-Team mutations in Picker, and automatic pane naming
  remain deferred.

## Dependencies

Ship Team naming before this popup so creation can require a name and
the directory supplies names with immutable IDs. Ship Server and unseated
CLI create first, then connect the popup write and shared automated notice.
Build on the read-only
popup at `0a120f3e`, the Team naming contract at `780698e5`, and the
[Team Message notice path](../add-team-messages/design.md#notice-recovery-admission-and-load)
at `85f465e1`. The
[Stage 2 command table](../rename-run-to-team/design.md#stage-2-explicitly-deferred)
owns its CLI placement. Use the existing
[Team lifecycle](../establish-formation-run-lifecycle/specs/formation-run-lifecycle/spec.md),
[Worker observation](../connect-workers-to-server/specs/worker-connection/spec.md),
authorized directory and Team status reads.

## Capabilities

### New Capabilities

- `herdr-formation-picker` provides initial seating for a named Team, an
  authorized Team directory and detail view, setup inspection in Herdr,
  and the shared initial coordinator notice.

### Modified Capabilities

None.

## Impact

The Herdr host manages the popup lifecycle. Azami supplies the launcher and
the three views, with English and Japanese controls and recovery guidance.
The bundled Worker provider retains its existing observation boundary.
