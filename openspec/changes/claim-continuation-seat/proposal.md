# Proposal

## Why

An occupied Claude conversation can continue in a background branch.
Delivery should follow the branch being used while Azami's own
deliveries must never move the seat.

## What Changes

- Follow the latest verified unframed UserPromptSubmit in the seated
  lineage. Count interactive, app and peer input under the same rule.
- Move all seats on the source binding across Teams on the same Node.
  Preserve each Member and Role, fence old placements and reservations,
  and notify the relevant coordinators of moves or Team-local conflicts.
- Share the existing admission and Receipt evidence and qualify the
  design through the real Worker and both Ledger backends.

## Capabilities

### New Capabilities

- `continuation-seat-claim`: Follow conversation use across branches while excluding Azami's own deliveries.

### Modified Capabilities

None.

## Impact

Reuse the shared rebind writer, Worker observations and native admission.
Add a scoped authority for verified conversation use. Existing coordinator
and Operator paths retain their scope. Codex is outside this change.
