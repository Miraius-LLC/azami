# Organize the CLI by noun

> Historical predecessor: its mapping records the earlier cutover. The sole
> current Stage 1 command contract is
> [rename-run-to-team/design.md](../rename-run-to-team/design.md#stage-1-authoritative-command-table).
> Do not implement this older table as a competing interface or rewrite completed
> verification history to match newer spellings.


## Why

The current CLI mixes bare actions, implicit actions, and resource groups
in one help list. v0.0.3 should make the object of an operation easy to
find while keeping frequent Member commands short. Scripts using moved
commands must be updated with the binary.

The enduring principles are recorded in
[ADR 0009](../../../docs/adr/0009-object-first-cli.md). This change owns
the concrete command mapping and breaking-change upgrade instructions.

## What Changes

- Put resource groups directly below `azami`, without a `formation`
  prefix: `run`, `member`, `task`, and `pane`.
- Keep `report` and `inbox` as short, canonical agent entry points.
- Use `run status` as the one advertised Run-state command.
- Show preparation and administration under an Advanced help heading:
  `server`, `worker`, `config`, and `hooks`. Advanced is a heading, not a
  command prefix.
- **BREAKING:** Accept only the new forms for moved operations in v0.0.3.
  Removed forms fail through ordinary argument validation.
- Update command strings in error recovery guidance to the new forms.
  Preserve JSON field names and non-command values, error codes, exits,
  actor selection, input channels, and operation semantics.
- Reserve `member current` for `discover-member-identity`; this change
  owns its location only. Do not rename `domain/formation` or its package.

The domain term is Task. The separate
[rename-assignment-to-task change](../rename-assignment-to-task/proposal.md)
owns the glossary, domain, Ledger, protocol, and JSON rename. The rename
implements task create/close/cancel/reports. This change owns other command
rearrangements and checks those Task operations against the integrated
help and layout; its JSON-preservation rules apply to layout
changes and do not constrain that separately specified rename.
The assign group is removed, including the earlier proposed assign create.
`task wait` is the selected location for a future wait operation; this
proposal does not define waiting behavior or advertise it before delivery.

## Command mapping

All rows omit the leading `azami`. Unchanged operations retain their
arguments and behavior. For moved operations, use the new action path
and its documented options. Removed forms are not accepted or redirected.

| Current v0.0.2 form | Canonical v0.0.3 form | Treatment of old form |
| --- | --- | --- |
| `assign <creation flags>` | `task create <creation flags>` | Removed |
| `assign close ASSIGNMENT ...` | `task close TASK ...` | Removed |
| `assign cancel ASSIGNMENT ...` | `task cancel TASK ...` | Removed |
| `assign reports ASSIGNMENT ...` | `task reports TASK ...` | Removed |
| `report ...` | Same | Canonical short entry |
| `inbox ...` | Same | Canonical short entry |
| `run panes` | `pane list` | Removed |
| `run start ...` | Same | Canonical |
| `run seat ...` | Same | Canonical |
| `run abandon-input ...` | Same | Canonical |
| `run end ...` | Same | Canonical |
| `status --run RUN [--as-member MEMBER]` | `run status --run RUN [--as-member MEMBER]` | Removed |
| `server [startup options]` | `server start [startup options]` | Removed; use start |
| `server --check-ready [--config FILE]` | `server check-ready [--config FILE]` | Removed; use check-ready |
| `server migrate [--config FILE]` | Same | Canonical |
| `worker [--config FILE]` | `worker start [--config FILE]` | Removed; use start |
| `worker join SERVER` | Same | Canonical |
| `worker recover SERVER` | Same | Canonical |
| `worker pairing SERVER` | Same | Canonical |
| `worker revoke SERVER NODE` | Same | Canonical |
| `config explain` | Same | Canonical |
| `install hooks` | `hooks install` | Removed |
| `uninstall hooks` | `hooks uninstall` | Removed |
| `hook-receipt` and its installed private forms | Same private forms | Remains hidden; installed hooks keep working |
| `help [COMMAND ...]`, `--help`, `-h` | Same facility, canonical paths displayed | Help for removed paths fails normally |
| `--version`, `-V` | Same | Unchanged |
| No current command | `task wait` | Placement only; no waiting semantics introduced here |
| No current command | `member current` | Placement only; implementation owned by `discover-member-identity` |

Global `--json` and leading `--lang` placement rules remain unchanged.
Use startup-specific options after `start`; Server's global `--config`
remains available. Unchanged Worker enrollment actions retain their
existing deployment-option behavior.
`task reports`, `worker pairing`, and `run abandon-input` keep their
established action names; this is a resource-oriented command layout,
not a blanket grammatical renaming of every leaf.

## Capabilities

### Modified Capabilities

- `formation-cli`: Advertise noun-oriented operation paths and grouped
  help, reject removed forms, and retain short agent commands. The current
  base is in `expose-formation-cli`, not yet consolidated. The delta also
  records CLI-wide argument rejection and Advanced help presentation; it does
  not change server, Worker, or hook execution contracts.

## Impact

Implementation affects clap definitions, localized help, command dispatch
parsing, command-string updates, rejection tests, and current CLI documentation/examples.
The command table is the migration inventory. The existing rule in
`docs/conventions/cli.md` that puts short verbs before orchestration and
administration becomes resource groups plus explicit short agent entries
and a separate Advanced heading. The clap source-of-truth, one-intent,
secret handling, language, and failure rules remain intact.
No protocol, Ledger, credential, package, or domain changes are required.
No runtime functionality is added for `member current` here.

## Upgrade checklist for the breaking change

Update these consumers together with the v0.0.3 executable or image:

| Consumer | Required update |
| --- | --- |
| Server launchers, service units, shell scripts | Replace bare server startup with `azami server start`; place startup options after start |
| Worker launchers and service units | Replace bare Worker startup with `azami worker start`, including deployment options |
| Readiness probes | Replace `server --check-ready` with `server check-ready`, preserving the selected configuration |
| Container image | Keep ENTRYPOINT as `["azami", "server"]`; change CMD to `["start", "--bind-address", "0.0.0.0"]`. Users overriding CMD for startup must include `start` themselves |
| Compose and external healthchecks | Use `azami server check-ready` in healthchecks and exec commands. Keep `compose_server run ... server migrate` working through the unchanged ENTRYPOINT |
| Workflows and verification scripts | Update `.github/workflows/server-image-check.yml` and other scripts that start services, probe readiness, or use moved paths |
| User and agent automation | Apply the mapping above to Task operations, status, pane listing, and hook installation/removal; update saved command templates |
| Guides and release notes | Update current README, setup, server operations, configuration, and agent integration instructions; publish this checklist in v0.0.3 release notes |

`report`, `inbox`, and the installed private `hook-receipt` forms are
unchanged command paths. Report arguments follow the post-rename contract:
old Worker instructions using --assignment must be corrected to --task
under the rename upgrade policy. Inbox and private receipt arguments remain
unchanged; path stability does not imply mixed-version compatibility.
Existing hooks do not require reinstalling solely for this layout change.
There is no command-specific redirect, replacement hint, or upgrade
handler beyond normal clap parsing and the existing CLI argument-error
mapping. Runtime scripts using removed forms must be corrected by their
owners before restarting the upgraded services.

Integrate this layout change and rename-assignment-to-task C+D into develop
at once as one verified candidate. Preservation of old Worker report
arguments applies only to layout edits in isolation; the integrated
contract uses --task and requires correcting old --assignment instructions.
