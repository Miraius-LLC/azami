## Why

A lost response can leave callers checking Team history by hand even when
the Ledger can safely recognize the original command.

## What Changes

- Recover eligible writes within the original invocation budget using their
  existing Command ID and input.
- Give an exact retry command when an eligible write remains uncertain.
  Keep the existing unknown-outcome exit and `retry_safe` value.

## Capabilities

### Modified Capabilities

- `cli-failures`: Define recovery for uncertain Ledger writes.

## Impact

CLI and client recovery only. Uses existing protocol and Ledger records.
