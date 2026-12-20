# Proposal

## Why

When Claude Code exits and a fresh conversation starts in the same pane,
the replacement cannot use the old seat. A stale coordinator currently
needs the owning Operator to restore it, even when the local Worker saw
both launches and the Team still has work in progress.

## What Changes

- Add `azami member reconnect` for a fresh foreground Claude Code
  conversation in the same live Herdr pane. Use the enrolled Worker to
  verify the new caller and confirm that all matching old launches in
  its retained history ended.
- Apply the same rules to a coordinator and every other Member. Preserve
  the Member, Role, work and Messages. Carry forward eligible pending
  Delivery through the shared placement write.
- Stop and give a specific next action if the caller, the previous
  process exit, or the same live pane cannot be verified, or if multiple
  placements qualify. Preserve the Operator's explicit recovery workflow.
- Limit this change to macOS and Linux and the qualifying Claude/Herdr
  route. Keep the existing Claude clear and transcript continuation
  behavior. Leave Codex, host restart and Herdr live update out of scope.

## Capabilities

### Modified Capabilities

- `coordinator-seat-recovery`: Add explicit same-pane agent recovery for
  a stale Member or coordinator and scope the existing owner-only
  authorization to its own recovery intent.

## Impact

The CLI, local Worker ingress, Herdr observation, Worker/Server contract
and shared rebind writer change. Enrollment and the existing Ledger
placement and Command records are sufficient. This adds no launcher,
seat grant, credential or migration.
