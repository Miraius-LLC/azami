# Proposal

## Why

Run does not clearly suggest a team of agents. One authoritative command table
is needed so parser, help and contact designs do not promise conflicting syntax.

## What Changes

- **BREAKING, Stage 1**: run becomes team; member current becomes member show;
  report becomes task write; inbox becomes task list; task reports becomes
  task read. Remove old aliases and the former actor flag.
- Adopt shared create/list/show/add/delete/move/rename/close/cancel/write/read/wait
  meanings. Replace team seat with atomic member add/delete/move, and coordinator
  lookup with member show coordinator. Keep per-verb batches atomic; defer mixed plans and Transfer.
- Use five common selectors, verified own-seat defaults and consistent primary
  positional targets. Require explicit destructive targets, task create recipients,
  and task close/wait Tasks. member show lists multiple own seats without guessing.
- Put the complete Stage 1 table at the start of design.md as the sole authority.
  Align root help and help setup, expose --version, and hide unshipped commands.
- Accept hidden ls/plural aliases only at input; keep help, completion and
  generated references canonical. Make help OBJECT equivalent to OBJECT --help,
  and keep bare objects non-executing usage errors.
- Preserve frozen stored contracts and IDs. General writes keep content-based
  replay across CLI spelling changes; only seating_intent uses a new version.
  Finish in-flight legacy seating retries with the old CLI before upgrade.
- Defer names, rename, titles, message write/read and cross-Team contact to Stage 2.
  member show coordinator is lookup only. See the separate
  [Team naming proposal](../2026-12-17-name-teams/proposal.md).

## Capabilities

### New Capabilities

- `team-interface`: Stage 1 public syntax, context resolution, authorized reads
  and discoverable help, with explicit stage boundaries.

### Modified Capabilities

None. Existing lifecycle and persistence contracts remain unchanged in Stage 1.

## Impact

CLI, adapters, help/locales/completion, skills, Worker guidance and consumers of
structured output. Shared Member rows depend on show-run-member-status. Help and
contact proposals must reference this table. No naming/title migrations or message
implementation belong to Stage 1. This change remains design only.

## Closure

The release uses the canonical Team, Task, Member and Message surface. The earlier Stage 1 aliases, mandatory recipients and staged compatibility assumptions no longer define the release contract.
