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
- Use `azami pane list` with neutral target-oriented JSON. Remove
  `azami target list` and the old inventory JSON in the same change.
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
- Use one composition decision for explicit plugin activation on
  Unix and Windows. Use Worker-held verified target kind and caller
  context for CLI operations. Keep Agent-specific verification in
  the Worker and move host alias mapping to the adapter.
- Give interactive setup a core stage followed by an optional plugin
  stage driven by contributions that declare their availability.
  Require confirmation of the plugin item to activate a new or
  disabled integration. General `--yes` leaves its activation unchanged.
  Complete setup with CLI guidance when no plugin is selected.
  Document the Herdr workflow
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
- Require a product build and CLI smoke test with the Herdr adapter
  excluded. Qualify matching binaries on a fresh v0.0.3 Ledger.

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

The affected code is in the bundled adapter, public plugin contract,
executable, Worker, client, Server, protocol and Ledger. Use existing
crates and switch each affected producer and consumer together. The
fresh-Ledger release needs no bridge for retired host-specific
representations. Preserve authority, ordering and evidence checks.
