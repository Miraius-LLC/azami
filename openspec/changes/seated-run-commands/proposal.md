# Proposal

## Why

A seated coordinator can already fill vacant Roles with `member add`. When every
Role is occupied, a Team cannot add another Member without changing how it was
started or creating a separate Team. Coordinators need to expand the current
Team while its Tasks and Deliveries continue.

## What Changes

- Verify filling vacant Roles (Stage A) separately using the Team CLI command table.
- Creating Roles with their initial seats (Stage B) adds repeatable `--new-role ROLE@LABEL` to `member add`. Each pair
  declares one new non-coordinator Role and its initial seat. One invocation
  validates and commits the whole batch. The existing vacant-Role form remains
  available in a separate batch.
- Reuse verified coordinator or explicit owning Operator authority, pane
  readiness and transaction fencing. Preserve existing Tasks, Deliveries,
  Formation snapshots and command identity on replay.
- Record added effective Roles as versioned facts. Reuse the protocol capability
  and reader-lease compatibility patterns in ADRs 0003, 0005 and 0011.

## Capabilities

### New Capabilities

- `seated-run-commands`: Seated Team authority, minimal pane discovery,
  coordinator Team operations and atomic expansion of active membership.

### Modified Capabilities

None among archived specs. The Formation-file format and historical start
facts remain unchanged.

## Impact

Role addition affects `member add` parser/help, client/protocol, application, server,
and ledger projection/replay. The command layout and selector behavior follow
[rename-run-to-team](../archive/2026-12-24-rename-run-to-team/design.md#stage-1-authoritative-command-table).
See the [implementation evidence](../../../docs/reviews/stage-b-seated-team-acceptance.md#automated-acceptance) and [remaining acceptance check](tasks.md#5-create-roles-with-initial-seats).
