## Why

A Task can have a Result while its admitted Delivery still lacks a Receipt.
Operators need a clear path to resolve the unknown input and close the
existing Task. A failed hook acknowledgement currently gives little detail
about the stage that failed, especially for the managed Worker.

## What Changes

- Resolve expired input as unknown during ordinary Task closure when the current assignee has reported a Result.
- Distinguish hook intake, session verification, persistence and acknowledgement failures in Worker diagnostics.

## Capabilities

### Modified Capabilities

- `run-ledger`: Specify recovery for a Result with unresolved Delivery input.

## Impact

No new command, protocol message, Ledger event, or migration is needed.

## Closure

The Server settles expired unknown input automatically, and Task close uses the current Result and admission rules. The manual abandonment workflow is retired.
