# Proposal

## Why

A Server refuses a Ledger once a newer Server has activated records that it cannot read. The Ledger stays safe, but the executable reports the generic `server_failed`. An operator who returns to an earlier build learns neither that the Ledger is newer nor what to do next.

## What Changes

- Report the refusal as `ledger_reader_incompatible` in the terminal, in JSON, and in the Server log, with the action to take.
- Keep the refusal itself, the Ledger, and every other startup failure as they are.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `cli-failures` — Classify a Ledger that a newer Server has used.

## Impact

Failure classification, its English and Japanese messages, and the failure documentation change. The change adds no command and no migration. Builds without it keep reporting `server_failed`.
