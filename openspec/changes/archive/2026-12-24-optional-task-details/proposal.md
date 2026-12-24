## Why

A Task can describe useful work without separate acceptance criteria, and
a coordinator can withdraw it without writing a reason.

## What Changes

- Make Task acceptance criteria and cancellation reasons optional.
- Preserve supplied text and show its absence in the existing views.
- Derive canceled state and cancellation notice eligibility from the
  recorded cancellation.

## Capabilities

### Modified Capabilities

- `formation-definition`: Separate example acceptance criteria from Task requirements.
- `task-create-delivery`: Carry absent Task details through delivery and reads.

## Impact

CLI help, Ledger replay and reconciliation, delivery notices, Task list,
MCP and Picker closure guidance.
