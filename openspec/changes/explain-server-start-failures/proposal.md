# Proposal

## Why

A Server that cannot start reports the generic `server_failed` for a missing or misspelled configuration file. The operator learns neither which file nor which setting to correct.

## What Changes

- Name the configuration file, and where available the line and the setting, under the existing `server_configuration_invalid` code.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `server-configuration-preflight` — Identify the configuration file and setting that stopped startup.

## Impact

Failure classification, its English and Japanese messages, and the failure documentation change. A rejected configuration file now exits with status 78 instead of 1. The change adds no command, and accepted configurations start as before.
