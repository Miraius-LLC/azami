# Proposal

## Why

Replacing a Ledger does not drain local Workers, native agent sessions,
or service managers. Retire the remaining pre-cutover endpoint paths
after operators can identify and settle the state those paths still serve.

## What Changes

- **BREAKING** Retire v1 marker acceptance on the native hook path once
  original deliveries have been reconciled. Keep the currently emitted
  v2 fallback and v3 reference, including late Receipt handling.
- **BREAKING** Retire managed delivery child v1 and v2 negotiation once
  the supported host, child, and rollback combinations use v3. Keep
  managed host control, persistent state, and live replacement.
- Retire obsolete hook entry points and wire forms only where current
  installers, receipt producers, and the retained rollback build no
  longer use them. Keep verified ownership migration and durable intake.
- Require an explicit service repair for retired launch definitions.
  Keep manager status, ownership checks, and the existing installer.
- **BREAKING** Require versioned global TOML and give a migration
  diagnostic before using any fallback settings. Keep explicit deployment TOML.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `message-delivery` — marker refusal and current hook intake.
- `service-autostart` — managed child negotiation and old registration repair.
- `cli-failures` — typed refusal of an unversioned global configuration.

## Impact

The changes apply to local CLI/configuration, hooks, receipt storage,
managed Worker processes, and login-service definitions. This proposal
keeps the Server's Event Registry, Ledger codecs, and wire behavior
outside the implementation scope. Each removal has its own release
condition and can land independently once its tests pass.
