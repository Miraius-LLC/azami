# Proposal

## Why

A Server that cannot start reports the generic `server_failed` for a missing or misspelled configuration file. The operator learns neither which file nor which setting to correct. A port that is already in use gives the same answer, even when the same Server is already running.

## What Changes

- Name the configuration file, and where available the line and the setting, under the existing `server_configuration_invalid` code.
- Name the occupied port and its listener as `listener_address_in_use`, a code that only the Server log carried before. Say so when another Server already runs there.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `server-configuration-preflight` — Identify the configuration file and setting that stopped startup.
- `cli-failures` — Identify an occupied Server port.

## Impact

Failure classification, its English and Japanese messages, and the failure documentation change. A rejected configuration file now exits with status 78 instead of 1. An occupied port keeps status 1. The change adds no command, and accepted configurations start as before.
