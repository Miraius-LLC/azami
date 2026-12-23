# Restore enrolled Team creation and Task pickup confirmation

## Why

An enrolled Node was reported unable to create a Team from its lead's
window without selecting Operator authority. Incoming Codex Tasks were
also reported as having unknown input even though the agents started work.

## What Changes

- Keep first Team creation available through the enrolled Worker when the
  source is a verified, eligible vacant target. Distinguish an unavailable
  observation from a confirmed denial of creation authority.
- Confirm Codex Task pickup from evidence for the original Delivery.
  Preserve uncertainty where evidence is missing and keep input single-shot.

## Capabilities

### Modified Capabilities

- `formation-run-lifecycle` — preserve the enrolled Worker route for first
  Team creation and explain a missing source observation.
- `task-create-delivery` — recognize exact pickup evidence for an original
  Codex Task while keeping Task recording and delivery evidence separate.

## Impact

The Team entry point, enrolled create preflight, the Worker Task input
route, and their regression fixtures. Reuse the existing enrolled
identity, Ledger admission, and Receipt paths.
