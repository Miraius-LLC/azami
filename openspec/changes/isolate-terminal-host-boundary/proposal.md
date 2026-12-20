# Proposal

## Why

The Herdr crate has a one-way Cargo dependency on the public plugin API.
Its source also implements Azami's conversation and launch verification,
while the executable's native agent modules import concrete Herdr types.
Changing terminal adapters therefore reaches code that authorizes seats
and orders Delivery with the lifetime of an agent conversation.

## What Changes

- Make the terminal adapter supply pane inventory, ordered changes,
  foreground process observations, and guarded terminal actions.
- Put native conversation resolution, owned-channel verification, seat
  evidence and Delivery policy in the existing Azami native and Worker
  modules. Wire Herdr into those modules at the executable's composition
  boundary.
- Extract the owned launch boundary before adding automatic Task Delivery.
  Move the independent Claude and terminal UI call sites in later steps.
- Keep current RPCs, saved identities and Ledger records compatible
  throughout the extraction.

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
