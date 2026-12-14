# Proposal

## Why

A coordinator seated in an agent pane cannot reach existing Member-authorized
Run operations through the CLI, and ordinary Members cannot inspect new panes.
Adding four colleagues should preserve the current Run and its active Tasks,
without distributing an Operator token to agent panes.

## What Changes

- Add explicit Member mode to pane listing and Run commands, composed with
  verified selector omission from `discover-member-identity`. Preserve explicit
  Operator mode and never switch credentials after a failure.
- Let verified active Members read a minimal deployment pane inventory; reserve
  Run and seating mutations for the current coordinator or owning Operator.
- Expose the existing same-Formation coordinator follow-on start contract using
  `source_run_id`; do not present a new Run as migration of current work.
- Stage A: add `azami member add` as one atomic, coordinator-authorized command
  for filling existing vacant Roles. Preserve the current Run, Tasks and Delivery
  state; do not vacate occupied seats or move existing work.
- Stage B follows Stage A: allow
  explicit additive non-coordinator Roles and their seats in the same active Run,
  with new versioned Ledger facts, capability-gated protocol support, and the
  existing reader-lease activation gate; old live readers block new writes and
  cannot rejoin after activation.
- Reuse pane-readiness guidance from `expose-formation-cli`; reject ambiguous
  labels, pending agent identity, stale observations and changed bindings.
- Record the durable authority boundary in proposed ADR 0011 and add staged
  acceptance criteria to TODO.md.

## Maintainer direction

Stage B follows Stage A: the coordinator may explicitly add non-coordinator
Roles to the active Run. This implements the direction that the coordinator
adds Members, including when no original Role is vacant, without stopping
current Tasks. Starting another Run alone does not meet that goal.

## Capabilities

### New Capabilities

- `seated-run-commands`: Explicit seated authority, minimal pane discovery,
  coordinator Run operations and atomic expansion of active membership.

### Modified Capabilities

None. The base Formation-file format and original Run-start facts remain
unchanged. Stage B adds effective Run Roles as separately recorded facts;
it does not rewrite historical Formation definitions or existing Events.

## Impact

CLI/main credential composition, client/protocol reads, application authority,
server projection and storage seating preconditions. Stage A reuses seating
Events and intent replay; Stage B requires additive versioned Events,
compatibility policy and projection changes. No Worker pairing changes,
Operator token copying, automatic pane/agent spawning, Task migration, or
broad delegation to ordinary Members. Terminology and command layout depend
on `rename-assignment-to-task` and `organize-cli-by-noun`.

This is a review draft for both stages. The Stage B direction is decided;
implementation follows Stage A and review of the complete contracts.
