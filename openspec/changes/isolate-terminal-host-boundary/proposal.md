# Proposal

## Why

The Herdr crate has a one-way Cargo dependency on the public plugin API.
Its source also implements Azami's conversation and launch verification,
while the executable's native agent modules import concrete Herdr types.
Changing terminal adapters therefore reaches code that authorizes seats
and orders Delivery with the lifetime of an agent conversation.

## What Changes

- Use the Herdr-free CLI workflow to assign responsibility. Seating,
  Task and Message commands, waiting, Results and `azami agent run codex`
  belong to Azami. A Member workflow without Herdr needs verified
  placement and caller evidence before those commands are available.
- Move features that require Herdr into its adapter, including pane
  inventory, guarded pane actions, popup presentation, plugin
  registration and Herdr-specific service discovery. Keep shared
  command authorization and the primary setup and service flows in
  Azami.
- Keep native provider and owned-channel verification in the existing
  native and Worker modules. Preserve current seat and Delivery
  guarantees during extraction. Qualify any additional terminal-free
  authority path separately before enabling it.
- Propose a build and smoke test with the Herdr adapter absent. The
  refactor keeps current RPCs, saved identities and Ledger records
  compatible.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

None. This is a source boundary change with the existing behavior and
security guarantees as its acceptance criteria.

## Impact

The affected code is in the bundled Herdr adapter, the public Rust plugin
contract, the executable and the Worker. The plan uses existing crates
and leaves terminal registration, configuration and release packaging in
their current ownership.
