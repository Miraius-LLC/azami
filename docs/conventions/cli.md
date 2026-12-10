# CLI conventions

These conventions describe the intended CLI. Run `azami --help` and
`azami server --help` for the commands and options available in the
installed executable. MCP tools are planned after v0.0.2.

## Agent-first interface

1. Express one user intent in one invocation.
2. Derive observable values such as revision, session, and pane from the system.
   Keep them out of the command inputs.
3. Use the clap command definitions as the source of truth for the CLI.
   Generate help and completion from those definitions and verify them against
   the behavior of the executable.
4. On every failure, return an enum code, whether retrying is safe, and the
   next command or commands to run. Use distinct exit codes for different
   kinds of failure. See the [CLI failure contract](../../openspec/changes/define-cli-failures/specs/cli-failures/spec.md)
   for stable codes and exit statuses.
5. Keep the top-level command set near 15. Use the defined configuration layers
   and command-specific flags. Do not add a generic `-c key=value` override.

Rank commands by how often agents use them. Put the short agent verbs first,
followed by orchestration and then administration.

Users install one executable, `azami`. Run the central server with
`azami server` and the node worker with `azami worker`. The central
server will also serve the web UI.

Provide a JSON output mode. Accept secrets through standard input or environment
variables. Keep secrets out of argv. For non-interactive authentication, read
the token from `AZAMI_TOKEN` or standard input.

### Human-readable output

Start with a short summary of the current outcome and the next action, when
there is one. State whether the command succeeded or failed. Show history
and listings only when requested through an explicit option. The existing
`--json` output contract applies independently of these display rules.

To read Assignment reports before accepting a result, run
`azami assign reports ASSIGNMENT --run RUN --as-member MEMBER`.
The command uses the Member identity verified by the local Worker.
Reports appear in ledger order. In JSON, a missing report body is
`null`. Use the returned `next_page_token` as `--page-token` to read
the next page. Omit `--page-size` to use the server default.

### CLI presentation language

Place `--lang` immediately after `azami`, as in
`azami --lang ja server --help`. The `--lang=ja` form also works.
A missing value, repeated flag, or a flag elsewhere before the argument
terminator is a usage error.

Help and terminal diagnostics use the first nonblank preference from `--lang`, `AZAMI_LANG`,
and the user configuration's `lang`. With no explicit preference, it
uses the OS locale and falls back to English. Unsupported explicit
languages and an unavailable user configuration also fall back to
English when those sources determine the preference. The supported display
languages are English and Japanese. Command names and option spellings
are the same in both languages.

### JSON output

Use `--json` before or after a command, up to the argument terminator `--`.
If you specify `--lang`, place it immediately after `azami`. A command
returns its success value under `result` on standard output. A failure
writes a JSON diagnostic to standard error with the same code, retry
safety, next commands, and exit status as the terminal diagnostic.
JSON diagnostic text stays in English. Help and version remain display
output. Server operational logs stay on standard output, followed by
the success record when the command completes successfully.

### Failure codes and recovery

Use `code` and `exit_code` to classify a failure. The `retry_safe` field
controls automatic retry eligibility. A command in `next_commands` can
provide help, diagnosis, or manual recovery.

| CLI code | Exit status | Retry safe | Next action |
| --- | ---: | --- | --- |
| `server_failed` | 1 | No | See `azami server --help`. Run `azami server migrate` when the diagnostic calls for a Ledger migration. |
| `invalid_arguments` | 2 | No | See the help command supplied with the diagnostic. Run help is available through `azami run panes --help`, `azami run start --help`, `azami run seat --help`, and `azami run end --help`. Status uses `azami status --help`. General and migration help are available through `azami --help` and `azami server migrate --help`. |
| `readiness_check_failed` | 4 | Yes | See `azami server --help` and check the listener and server settings before probing again. |
| `readiness_starting` | 16 | Yes | Wait for `Server listening`, then repeat `azami server --check-ready` with the same server settings. |
| `output_failed` | 74 | No | Check the output destination and inspect the command's effects before retrying. See `azami --help`. |
| `invalid_configuration` | 78 | No | Use `azami config explain` and correct the source named in the diagnostic. |
| `worker_receipt_socket_path_too_long` | 78 | No | Shorten `XDG_RUNTIME_DIR` or unset it to use the default. The message identifies the socket path. |

For `azami run seat`, repeat the same Run, command ID, and selection to
recover a recorded result. The server checks the stored intent before the
CLI resolves current seats or pane labels. A changed selection using the
same ID returns `ledger_command_conflict`. Records made before intent
tracking still require the original resolved plan.

The following shared client classifications describe Operator and Member
connection diagnostics and the Run start, seat, end, and status commands.

| Client or Run code | Exit status | Retry safe | Next action |
| --- | ---: | --- | --- |
| `client_deadline_exceeded`, `client_unavailable` | 7, 8 respectively | Only when the CLI can repeat the original operation | Use the supplied retry command when `retry_safe` is true. For a start or seating write with no confirmed result, `retry_safe` is false and the CLI supplies `azami status --run` with the affected Run ID. For a connection or picker read failure, follow the command-specific help or configuration guidance supplied with the diagnostic. |
| `client_outcome_unknown` | 9 | No | For Run start, seat, and end, inspect the affected Run with the supplied `azami status --run` command before submitting another write. |
| `client_endpoint_rejected`, `client_tls_failed` | 10, 11 respectively | No | Use `azami config explain` to inspect the resolved origin and settings. |
| `client_authentication_failed` | 12 | No | For Operator and Run command diagnostics, use `azami config explain`. For Member connection enrollment guidance, see `azami worker join --help`. |
| `client_protocol_incompatible`, `client_server_error_unknown` | 13, 14 respectively | No | Check the installed client with `azami --version`. |
| `client_member_credential_rejected` | 15 | No | Restore the intended Member's Worker binding without changing actors. Member connection diagnostics point to `azami worker --help`. Run command diagnostics point to `azami config explain`. |
| `run_actor_required` | 6 | No | Check the configured server with `azami config explain` and use an actor authorized for the Run. |
| `run_not_found` | 5 | No | Verify the Run ID and check the resolved origin with `azami config explain`. |
| `ledger_event_kind_unavailable` | 5 | No | Check server readiness with `azami server --check-ready` and verify that the Ledger supports the required event. |
| `ledger_command_conflict` | 5 | No | Use the supplied `azami status --run` command to inspect the requested Run before deciding what to do next. |
| `run_ended`, `run_has_open_assignments` | 5 | No | Inspect the recorded state or outstanding work before choosing a new action. Follow the help command supplied with the diagnostic. |

Use `azami run abandon-input --run <RUN> --delivery <DELIVERY> --reason <REASON>`
to record an unknown input outcome after the server's admission lease and
grace period expire. The reason belongs to this invocation. Use
`azami run end --run <RUN>` separately when the Run meets its closure
conditions. If the abandonment response is lost, inspect the affected Run
with the supplied `azami status --run` command before deciding what to do.
An active lease diagnostic supplies the same status command. When the server
supplies the deadline, the terminal shows the earliest abandonment time and
JSON reports it as `abandon_after_unix_ms`.

Status and inbox display the Receipts available to the authenticated
actor. The JSON fields `stage_code` and `source_code` give stable English
codes alongside the corresponding protocol numbers. `source_at` is
the observation time and `occurred_at` is the server recording time.
Each is either `null` or an object with `seconds` and `nanos`. Use
`event_id` to correlate the Receipt with the ledger. The
`after_run_end` flag marks Receipts recorded after Run end.

Delivery notices include a stable English `reason_code` in JSON. Pending
input uses `handoff_outcome_unknown`. A deferral can include
`non_submission` with `route_code` and `reason_code`. A recorded
abandonment uses `operator_reported_unknown_outcome` and carries the
Operator's original explanation separately as `detail`. The existing
Operator and Member read permissions determine which notices appear.

A status read shows current Run state. After an uncertain start, a missing
Run can mean the start is still in progress. After an uncertain seating
change, the number of seated Roles alone cannot distinguish plans that
leave that count unchanged.

The shared client also recognizes the following seating and handover
rejections with exit status 5 and retry safety false:
`seating_plan_stale`, `seat_binding_changed`, `target_session_ineligible`,
`role_occupant_changed`, `seating_plan_conflict`,
`member_has_open_assignments`, `handover_set_changed`, and
`coordinator_role_required`. Refresh the relevant Run and binding evidence
before confirming new intent. An invalid Run RPC argument uses
`invalid_arguments` and exit status 2.

### Load and failure classification

The [work and check failure follow-up](../../openspec/changes/define-work-check-failures/tasks.md)
tracks four classifications that currently have report-level coverage
and await executable command paths. A failed check uses `check_failed`
(exit status 3, retry safety false), a timeout uses `timeout` (124, true),
and resource exhaustion uses `resource_exhausted` (75, true). A check
handler supplies its next command. A retry uses the existing candidate
and work item. A recognized but unavailable command uses
`not_implemented` (69, false) with that command's help invocation.

Place heavy work such as builds, tests, and checks through node resource
reservation. The server enforces a concurrency limit per node and queues work
that exceeds the limit.

## Configuration

The [shared configuration requirements](../../openspec/changes/add-shared-config/specs/shared-config/spec.md)
define setting sources, precedence, and diagnostics.
`azami config explain` reports each effective public value and its source
for the local invocation. Use `--json` for stable keys and source
identifiers under `result`. The default display language source identifies
`os_locale` or `english_fallback`. If a configuration source is invalid
or unreadable, the command reports `invalid_configuration` on standard
error and exits with status 78. Correct the source in the diagnostic and
rerun `azami config explain`.
See [explicit server deployment files](../../openspec/changes/add-shared-config/design.md#select-the-server-deployment-file-explicitly)
for deployment files and listener overrides.

## Setup and remote access

`azami setup` is interactive for people and fully non-interactive through flags
or a TOML file for agents and CI. Each node installs its own skills for Claude Code and Codex using setup
or the manual install command. MCP registration follows when tools ship. The server does not push skills to nodes.

Remote use over a private network is a first-class path. Setup lists a detected
Tailscale address first among listen-address choices. Detect it using
`tailscale ip` or the `100.64.0.0/10` range. Require TLS beyond loopback,
including on a tailnet. On a tailnet, use a Tailscale certificate for the
MagicDNS name via `tailscale cert`. Otherwise, the operator supplies the
certificate. Workers and clients enroll through revocable pairing links that
carry the server address and a scoped token.

## Installation and updates

| Command | Purpose |
| --- | --- |
| `azami install <target>` | Install a plugin, azami skills, MCP registration, or agent receipt hooks. |
| `azami uninstall <target>` | Remove a plugin, azami skills, or MCP registration. |
| `azami update [target]` | Update one target when supplied, or azami and every external plugin when omitted. |

Plugin targets include a name such as `herdr`, a local path such as `./path`,
and `github:owner/repo[@version]`. Use `skills` for azami's own skills.
The `mcp` registration target is planned alongside the MCP tools.

Nest plugin `list`, `enable`, and `disable` under `azami config`. Track
installed plugins in a registry. Installing a plugin and enabling it are
separate steps. A plugin runs only after explicit enablement. Flags support
unattended use, and prompts are limited to interactive use. The bundled Herdr
integration is an explicit one-command case. Installing `herdr` enables the
bundled Formation plugin and registers its UI manifest with Herdr.

The `azami-plugin.toml` manifest declares `id`, `version`, `min_azami_version`,
`platforms`, `runs_on` (server or node), hooks, and filters. Actions react to
events through named core hooks. Filters return a transformed value and declare
a timeout and an `on_error` policy of pass or block.

Install manifest-declared skills where each provider reads them and track the
installed files so they can be updated or removed with the plugin. Phase 1 fixes
the manifest and hook contract and uses both for bundled plugins, including
the Herdr integration. In Phase 2, azami loads user-authored
plugins in any language from `~/.config/azami/plugins/<id>/` as external
processes that exchange versioned JSON.

Detect azami's install channel from the executable path. For Homebrew and mise,
`azami update` prints the corresponding package-manager command to run. For a
direct install, verify the checksum before atomically switching the `current`
symlink. Cache version checks for 20 hours, provide a way to disable them, and
keep them silent in non-interactive environments and CI.

Bundled items follow the azami binary's version. The first run of a new version
reconciles the bundled Herdr plugin, azami skills, and MCP registration. Skip
external plugin versions whose `min_azami_version` exceeds the running version.
If an update increases a plugin's required permissions, such as by changing
`runs_on`, require explicit re-enablement.

## Shell integration

Leave shell startup files untouched by default. Homebrew and mise manage PATH,
and the Homebrew formula ships completions. Direct installation puts the binary
in `~/.local/bin` and prints the PATH line only if it is missing.

Interactive setup offers to add PATH and completion to `~/.zshrc` or
`~/.bashrc`, selected from `$SHELL`. The default answer is No. Use a marked,
idempotent block that `azami uninstall` can remove. Non-interactive setup edits
startup files only with `--modify-shell-rc`.

`azami completion zsh|bash` prints the completion script for the selected shell.
List this top-level command alongside the other administration commands in help.
`azami doctor` checks PATH and completion and prints the fix. Phase 1 provides
static completion for subcommands and flags. Dynamic completion comes next.
It queries the central server for Formation and Run IDs, members, nodes, and
plugins, with a short timeout and a cache. Every node sees the same candidates.
When the server is unreachable, offer no dynamic candidates and stay silent.

## Proposed xtask checks

- Model representative workflows and assert that each intent completes in one invocation.
- Reject clap inputs for observable revision, session, and pane values and any generic `-c key=value` override.
- Compare generated help and static completion with the clap definitions, then exercise the parser for listed commands and flags.
- Check that top-level help lists agent verbs first, followed by orchestration and administration, with `completion` in the administration group and plugin controls under `config`.
- Check that the distribution supplies one `azami` executable with `server` and `worker` subcommands. Verify the web UI entry point when it ships.
- Exercise each declared failure kind, checking the enum code, retry safety, next commands, and exit code.
- Compare a failing check with timeout and resource exhaustion, and verify retries reuse the candidate and work item.
- Submit heavy work beyond a node's concurrency limit and verify the server queues the excess.
- Parse JSON-mode output for representative success and failure cases.
- Check the clap definitions for secret-bearing argv fields and exercise both stdin and environment token input.
- Verify configuration precedence and origin reporting with fixtures for all registered configuration layers and check the location reported for an unknown TOML key.
- Exercise each install target and verify that ordinary plugin installation preserves the explicit enablement step.
- Check manifest fixtures for required declarations, filter policies, and the bundled plugins' hook contract.
- Test target-specific and untargeted updates with channel fixtures and check direct-install checksum rejection and atomic activation.
- Exercise bundled reconciliation, incompatible external versions, permission increases, and version-check caching, opt-out, and silence.
- Run setup with isolated shell files to check the default No, the explicit non-interactive opt-in, repeat setup, and block removal.
- Simulate a detected tailnet address and verify listen-address ordering, TLS requirements, and revoked pairing links.
- Once dynamic completion is available, exercise the cache and confirm silent empty results when the server is unreachable.

## Proposed top-level subcommands

The frequent agent verbs come
first, followed by orchestration. The administration group starts at `setup`.
It includes `completion` near `doctor` and ends with the less frequently invoked
service commands `server` and `worker`.

| Subcommand | Purpose |
| --- | --- |
| `report` | Report progress or a result on an assignment. |
| `send` | Send a message. |
| `inbox` | Read incoming messages. |
| `status` | Inspect the current state of a Run. |
| `recall` | Search run and assignment history by text and return bounded JSON results. |
| `run` | Inspect observed panes, start a Formation Run, or manage an existing Run. |
| `assign` | Give a member work with a scope and acceptance criteria, or accept the result and close an Assignment. |
| `member` | Attach an agent in an existing pane to a Run. |
| `node` | Inspect the nodes available to a Run. |
| `setup` | Configure this node interactively or from flags or TOML. |
| `install` | Install a plugin, azami skills, MCP registration, or agent receipt hooks. |
| `uninstall` | Remove an installed target. |
| `update` | Update one target or refresh azami and all external plugins. |
| `config` | Explain effective configuration and manage plugin enablement. |
| `completion` | Print a zsh or Bash completion script. |
| `doctor` | Diagnose PATH and completion and print fixes. |
| `server` | Run the central server. |
| `worker` | Run the node worker. |

### Open questions

- Where should Formation validation and enrollment live within the command set?
- Should there be nested plugin-specific install and remove forms alongside
  the top-level verbs, and which uninstall invocation removes the shell block?
- What are the flag names and the complete JSON output schema?
- What precedence should future commands use when an option is available as
  both an environment variable and a flag? How should they resolve stdin
  and environment tokens supplied together?
- How are pairing links passed through an allowed secret input and revoked?
- What timeout and cache lifetime should dynamic completion use?
