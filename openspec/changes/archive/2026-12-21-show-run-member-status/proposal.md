# Proposal

Superseded by the [current Team member overview](../../../../apps/cli/src/run_member_status.rs) and the [required overview contract](../2026-12-25-retire-pre-v003-peer-paths/specs/run-member-status/spec.md).

## Why

Coordinators currently join pane observations and individual Task reports to
find who owns work and where to check next. Two Members waiting in their
windows on questions about canceled work illustrate why report waiting alone
cannot replace a Member overview.

## What Changes

- Extend `azami run status` with one logical entry per visible seated Member: seat,
  open Tasks, latest authored report, latest canceled Task and pane observation.
- Keep canceled work separate from open work; show evidence and inspection
  commands without diagnosing stalled work from activity or silence.
- Add an optional JSON overview and protocol capability; preserve existing
  fields, old database data and baseline operation against older dev servers.
- Limit ordinary Members to their own row and authorized report metadata.
- Include eight-Member English/Japanese examples and cancellation scenarios.

## Capabilities

### New Capabilities

- `run-member-status`: Authorized Member ownership, report and observation
  summaries in the existing Run status read.

### Modified Capabilities

None. Existing Run ledger persistence and baseline status contracts remain.

## Impact

Application Run reads, server observation projection and status handler,
additive protocol bindings/capability, shared client, CLI/locales and focused
tests. No new command, polling service, Worker protocol, stored Event, schema
migration, report-body search or automatic intervention. This is design only.
