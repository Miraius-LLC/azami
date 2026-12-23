# Proposal

## Why

The Herdr crate has a one-way Cargo dependency on the public plugin API.
Its source also implements Azami's conversation and launch verification,
while the executable's native agent modules import concrete Herdr types.
Changing terminal adapters therefore reaches code that authorizes seats
and orders Delivery with the lifetime of an agent conversation.

The completed boundary is a minimum condition for releasing v0.0.3.
The staged work can land incrementally before release qualification.

## What Changes

- Make the core vocabulary independent of terminal implementations.
  Use verified targets and seats in the CLI, configuration, diagnostics,
  skills, documentation, initial setup and Rust interfaces. Keep Herdr
  names and pane conventions inside the plugin and one executable
  composition boundary.
- Replace `azami pane list` with `azami target list`. Keep both commands
  and their JSON formats during the bundled migration, then remove
  the old command and JSON for the final v0.0.3 release.
- Use the Herdr-free CLI workflow to assign responsibility. Seating,
  Task and Message commands, waiting, Results and `azami agent create codex`
  belong to Azami. A Member workflow without Herdr needs verified
  placement and caller evidence before those commands are available,
  including an unseated CLI-owned coordinator that creates the first
  Team through the existing enrolled Worker authorizer without an
  Operator credential, then assigns the first Task.
- Move features that require Herdr into its adapter, including pane
  inventory, guarded pane actions, popup presentation, plugin
  registration and Herdr endpoint configuration. Keep shared command
  authorization, general setup and the full Worker service lifecycle in
  Azami.
- Give interactive setup a core stage followed by an optional plugin
  stage driven by contributions that declare their availability and
  initial selection. Preselect a new available Herdr installation, preserve
  an explicit disablement, and use the same defaults for `--yes`. Complete setup with CLI guidance when no plugin
  is selected. Document the Herdr workflow
  with the plugin.
- Package the dedicated skill under `plugins/herdr/skills/` in the
  plugin payload. The core role skills and revision inventory ship
  separately. The plugin supplies its bundle through the public
  contract; the shared installer applies it on enablement and removes
  its owned installation on disable or removal.
- Keep native provider and owned-channel verification in the existing
  native and Worker modules. Preserve current seat and Delivery
  guarantees during extraction. Qualify any additional terminal-free
  authority path separately before enabling it.
- Require a product build and CLI smoke test with the Herdr adapter excluded. The
  refactor keeps current RPCs, saved identities and Ledger records
  compatible.

## Capabilities

### New Capabilities

- `terminal-independent-cli`: a qualified core CLI workflow, optional
  terminal services, plugin-owned skill lifecycle and plugin-excluded
  verification.

### Modified Capabilities

- `member-identity`: diagnose a missing verified observation in core and
  let the selected adapter supply its own recovery hint.
- `service-autostart`: keep Worker registration independent of optional
  integrations and preserve validation when an adapter resolves an
  implicit endpoint.

## Impact

The affected code is in the bundled Herdr adapter, the public Rust plugin
contract, the executable and the Worker. The plan uses existing crates and stages user-visible changes separately
from extraction. Preserve recorded identities and the supported wire
and Ledger contracts.
