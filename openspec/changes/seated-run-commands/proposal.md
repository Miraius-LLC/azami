# Proposal

## Why

The pre-fold candidate exposed both `member add` and `run seat` for membership
changes. Reported command reviews and an agent's hesitation motivate one
seating entry point. Preserve the implemented add-only safety and coordinator
authority while making add, replace and remove distinguishable in one help page.
The reviewed Stage A fold is implemented as `run seat --add`; extended
workflow acceptance and Stage B remain separately tracked.

## What Changes

- Add explicit Member mode to pane listing and Run commands, composed with
  verified selector omission from `discover-member-identity`. Preserve explicit
  Operator mode and never switch credentials after a failure.
- Let verified active Members read a minimal deployment pane inventory; reserve
  Run and seating mutations for the current coordinator or owning Operator.
- Expose the existing same-Formation coordinator follow-on start contract using
  `source_run_id`; do not present a new Run as migration of current work.
- Stage A: fold `azami member add` into `azami run seat --add ROLE@LABEL ...`
  with explicit `--as-member` for coordinator authority, as one atomic command
  for filling existing vacant Roles. Preserve the current Run, Tasks and Delivery
  state; do not vacate occupied seats or move existing work.
- Make `--add` mutually exclusive with explicit `--seat`, `--vacate` and
  `--reseat`; preserve automatic IDs and historical add-only intent replay.
  Remove the separate `member add` entry when implemented; keep `member current`.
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
