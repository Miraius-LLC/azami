# Design

> Historical predecessor: its mapping records the earlier cutover. The sole
> current Stage 1 command contract is
> [rename-run-to-team/design.md](../rename-run-to-team/design.md#stage-1-authoritative-command-table).
> Do not implement this older table as a competing interface or rewrite completed
> verification history to match newer spellings.


## Context

See [proposal.md](proposal.md#command-mapping) for the complete mapping.
The inspected checkout is based on develop
`f9edc7c6a8f0945ac946d75142108be11244a937`; HEAD, develop, and the locally
cached origin/develop matched. No remote freshness claim is made.

The inventory comes from `apps/cli/src/lib.rs` (Command and its nested
enums), `apps/cli/src/formation.rs` (RunSubcommand), and
`apps/cli/src/config.rs` (ConfigCommand), cross-checked against installed
Azami help. The hidden hook entry is intercepted before ordinary clap
parsing. `apps/cli/src/help.rs` localizes one clap tree with a single
subcommands list; it also special-cases some parent/name combinations.
`apps/cli/src/failure.rs` and `formation.rs` emit command strings inside
structured diagnostics. These are upgrade concerns, not just
changes to an English help banner.

Read-only reference observations on 2026-12-12:

| Help command executed | Observed pattern used here |
| --- | --- |
| `herdr --help` | Common commands and Advanced commands are separate headings; resource groups sit directly below herdr |
| `herdr agent --help` | Resource-local actions such as list, get, read, and prompt |
| `herdr pane --help` | Resource-local list/current/get and other actions |
| `herdr server --help` | Server actions under one resource; bare server is also supported |

Only these four Herdr help commands ran. This adopts the navigational
pattern, not Herdr's command set, runtime operations, or authorization.
Azami requires explicit start for service processes.

## Goals / Non-Goals

**Goals:** A flat resource-oriented help surface, short repeated agent
operations, and explicit action paths that reach the existing handlers.

**Non-Goals:** A new `azami formation` namespace, a package/domain rename,
new server/Worker lifecycle behavior, automatic identity discovery here,
new flags, a completion command, or changed JSON fields and error classifications. The command
layout does not change database or protocol boundaries.

## Decisions

### Keep frequent Member operations short

Advertise run, member, task, and pane at the top level. Task is the
domain noun; assign is a verb and is not a resource group.
Keep report and inbox as canonical short operations, not hidden aliases
of longer new commands. Adding report submit or member inbox would add
words to every agent turn without resolving an ambiguity in today's
operations. Preserve the existing reports and pairing leaf names.

### Put status under run

Choose `azami run status`. The existing operation requires a Run selector
and optionally a verified Member actor; it reads Run state rather than
server health, Worker health, or Member identity. Keeping it next to
start/seat/end makes that scope discoverable. A top-level canonical status
would retain an ambiguous cross-resource name; member status would
misrepresent the Operator form. Remove top-level status. Do not add another spelling or change selectors.

Move run panes to pane list because it lists observed panes before a Run
exists and currently does not require a Run ID. Keep run abandon-input
where it is: this bounded reorganization does not need a new Delivery
resource just to move an existing Run-scoped recovery action.

### Show setup under Advanced

The intended English top-level help, when Member discovery is integrated:

```text
Usage: azami [OPTIONS] <COMMAND>

Commands:
  run       Start, seat, inspect, and end Runs
  member    Inspect the current Member context
  task      Create, close, cancel, and inspect Tasks
  pane      List observed panes
  report    Record Task progress or a result
  inbox     Read incoming Task notices
  help      Show command help

Advanced:
  server    Start, check readiness, or migrate the server
  worker    Start, enroll, recover, or revoke a Worker
  config    Explain effective configuration
  hooks     Install or uninstall delivery receipt hooks

Options:
      --lang <LANGUAGE>
      --json
  -h, --help
  -V, --version
```

This is a proposed help example, not observed executable output. Until
`discover-member-identity` is implemented, omit member rather than showing
a dead command. Advanced is visible in normal help; it is not a flag,
permission boundary, or `azami advanced` prefix. Localize headings and
summaries through existing English/Japanese presentation rules.

Keep parsing/help/completion metadata in clap. Adapt the existing help
renderer to group visible subcommands by presentation metadata rather
than maintaining an independent hand-written command list. Account for
parent-aware localization keys when moving hooks and status. Ensure the
English fallback also uses the canonical grouping.

### Parse only the selected command paths

Define the new actions directly in clap and dispatch to existing operation
handlers. Remove the entire assign group, including its creation and subcommand
forms, plus bare server/worker startup,
status, run panes, install/uninstall groups, and the --check-ready action
flag. Bare resource groups without a required action fail normally;
explicit --help displays their action groups without running anything.
Do not add argv rewriting, alias dispatch, old-help forwarding, dedicated
migration errors, or a table-driven replacement suggestion engine.
Ordinary clap behavior and the existing argument failure mapping apply.

Keep argument values and the `--` terminator under typed parsing. Carry
configuration to the same owning handler: document startup options after
start, preserve Server's global config option, and preserve deployment
option behavior for unchanged Worker enrollment actions. Preserve stdin,
actor selection, request identity, and validation within each operation.
The private hook-receipt interception and its installed forms remain
unchanged. Report and inbox need no extra command words. Their arguments follow
the post-rename contract; old Worker report instructions using --assignment
must be corrected to --task under the rename upgrade policy.

### Update recovery commands while preserving JSON structure

Rewrite command strings in next_commands, retry commands, and any other
diagnostic text containing an invocation to the selected new paths.
Keep JSON field names, non-command values, error codes, retry safety,
exit statuses, and streams unchanged. Apply the same command formatting
to terminal and JSON diagnostics so neither recommends a removed path.
Audit failure.rs, formation.rs, localized messages, and Worker-generated
guidance. Do not change report/inbox instructions merely for this layout.
Tests compare fixed responses and command identities, allowing only the
specified command-string changes in diagnostics.

### Reconcile owning conventions and parallel changes

[ADR 0009](../../../docs/adr/0009-object-first-cli.md) owns the lasting
command-shape decision. [CLI conventions](../../../docs/conventions/cli.md)
now reference it in place of the verb-first ordering rule. This change
owns the mapping and upgrade requirements described above. Update
current examples in the README, getting-started, configuration, operations,
and agent integration guides when the implementation ships; keep historical
release/experiment records accurate to their old version. Link the upgrade checklist rather than duplicating it across guides.

The formation-cli delta modifies complete requirement blocks from
`expose-formation-cli` for command exposure, pane listing, and state
inspection and recovery command spelling. Reconcile references to removed
commands in other owning specs during implementation; their runtime
contracts remain unchanged. Archive the foundational formation-cli change before
this dependent MODIFIED delta and reconcile concurrent modifications to
the same requirements before archive.

`discover-member-identity` owns all semantics of member current; coordinate
only the command spelling and visibility when delivered. The pairing UX
change keeps worker pairing/join names and owns their prompts/output. The
private-network trust change owns later enrollment operations. This work
does not add their planned commands to current help. The ADR does not change domain/formation or dependency direction.

## Risks / Trade-offs

- Existing service commands fail after upgrading → update launchers,
  container defaults, healthchecks, and workflows with the binary; use
  the [upgrade checklist](proposal.md#upgrade-checklist-for-the-breaking-change).
- Recovery guidance can recommend a removed command → audit all rendered
  command strings and test representative terminal/JSON failures.
- New action words can be mistaken for user data → use typed clap parsing
  and test positional values, flags, and the argument terminator.
- Help can show unimplemented Member discovery → include member only when
  the separately owned operation is available.

### Preserve the container action boundary

Keep ENTRYPOINT as `["azami", "server"]` and set CMD to
`["start", "--bind-address", "0.0.0.0"]`. Adding start to ENTRYPOINT
would turn the documented `compose_server run ... server migrate` into
an invalid start invocation. Users replacing CMD for startup must include
start in their replacement arguments. Healthchecks and exec commands use
`azami server check-ready`; they invoke the binary directly rather than
appending to ENTRYPOINT.

## Migration Plan

Ship this layout change together with rename-assignment-to-task C+D
as one integration candidate, merged into develop at once. Include the
parser, help, recovery-command updates, container/workflow updates, current
guides, and release notes; never land a half-switched public surface. The checklist
in proposal.md is the upgrade inventory. Release notes must clearly mark
the break and show users which launchers and command templates to edit.
Validate new paths and ordinary argument rejection of removed paths with
isolated fixtures; parsing a removed form must not start a service or
mutate state. Preserve report, inbox, and installed hook-receipt coverage.
No Ledger or credential migration is required. A rollback must restore
matching launcher and healthcheck commands along with the old binary.
The proposal stage runs document validation only; runtime claims require
implementation evidence.

## Task naming boundary

The [rename-assignment-to-task change](../rename-assignment-to-task/proposal.md)
owns the domain, glossary, Ledger, protocol, and JSON rename.
The rename implements task create/close/cancel/reports. This proposal owns
other command rearrangements and checks the resulting Task operations
against the new help and layout, without duplicating their implementation.
Its unchanged-JSON rules
apply to layout edits, not the separately specified rename. Task wait is
a reserved operation location, not an implemented operation in this change.

Existing requirement names remain unchanged for delta matching; terminology
renaming and reconciliation belong to rename-assignment-to-task.

The preservation baseline for JSON, error codes and arguments is the contract after `rename-assignment-to-task`. Report/inbox placement remains unchanged, but old Worker `report --assignment` instructions require correction to `--task`; only the private receipt contract remains unchanged without that rename.

Preserving old Worker report arguments describes only what layout edits alone do not change. The integrated C+D and layout candidate uses `--task`; it does not accept old `--assignment` report instructions.
