# Proposal

## Why

An occupied Claude conversation can continue in another foreground branch.
Delivery should follow the branch being used while Azami's own
deliveries must never move the seat.

## What Changes

- Follow the latest verified unframed UserPromptSubmit in the seated
  lineage when the provider independently verifies its foreground attachment.
  Count explicit interactive, app, Remote Control and peer input on
  that verified branch. Exclude Claude's own completion notifications.
- Move eligible source placements across Teams on the same Node.
  Carry the original placement lineage through subsequent moves.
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
and Operator paths retain their scope. Detached Claude providers and
Codex are outside this release.
