# CLI conventions

These conventions describe the intended CLI. Run `azami --help` and
`azami server --help` for the commands and options available in the
installed executable. The Worker and MCP service commands are placeholders
until their runtimes are wired.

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
`azami server`, the node worker with `azami worker`, and the MCP endpoint over
standard input and output with `azami mcp`. These are top-level service
subcommands. The central server serves the web UI.

Provide a JSON output mode. Accept secrets through standard input or environment
variables. Keep secrets out of argv. For non-interactive authentication, read
the token from `AZAMI_TOKEN` or standard input.

### Human-readable output

Start with a short summary of the current outcome and the next action, when
there is one. State whether the command succeeded or failed. Show history
and listings only when requested through an explicit option. The existing
`--json` output contract applies independently of these display rules.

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
A failure to write a command result reports `output_failed` and exits with
status 74. Check the output destination and inspect the command's effects
before retrying.

### Load and failure classification

Use distinct result codes for a failing test or check and for work interrupted
by a timeout or resource exhaustion. Mark timeout and resource exhaustion as
retryable. Retrying uses the existing candidate and work item.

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
or a TOML file for agents and CI. Each node installs its own skills and MCP
registrations for Claude Code and Codex using setup or the manual install
command. The server does not push skills to nodes.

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
| `azami install <target>` | Install a plugin, azami skills, or MCP registration. |
| `azami uninstall <target>` | Remove a plugin, azami skills, or MCP registration. |
| `azami update [target]` | Update one target when supplied, or azami and every external plugin when omitted. |

Plugin targets include a name such as `herdr`, a local path such as `./path`,
and `github:owner/repo[@version]`. Use `skills` for azami's own skills and
`mcp` for provider MCP registration.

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
- Check that the distribution supplies one `azami` executable with `server`, `worker`, and `mcp` subcommands, then verify stdio MCP and the server's web UI entry point.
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

These 19 entries follow the order of agent use. The frequent agent verbs come
first, followed by orchestration. The administration group starts at `setup`.
It includes `completion` near `doctor` and ends with the less frequently invoked
service commands `server`, `worker`, and `mcp`.

| Subcommand | Purpose |
| --- | --- |
| `report` | Report progress or a result on an assignment. |
| `send` | Send a message. |
| `inbox` | Read incoming messages. |
| `status` | Inspect the current state of a Run. |
| `recall` | Search run and assignment history by text and return bounded JSON results. |
| `run` | Start or manage a Formation Run. |
| `assign` | Give a member work with a scope and acceptance criteria. |
| `member` | Attach an agent in an existing pane to a Run. |
| `node` | Inspect the nodes available to a Run. |
| `setup` | Configure this node interactively or from flags or TOML. |
| `install` | Install a plugin, azami skills, or MCP registration. |
| `uninstall` | Remove an installed target. |
| `update` | Update one target or refresh azami and all external plugins. |
| `config` | Explain effective configuration and manage plugin enablement. |
| `completion` | Print a zsh or Bash completion script. |
| `doctor` | Diagnose PATH and completion and print fixes. |
| `server` | Run the central server. |
| `worker` | Run the node worker. |
| `mcp` | Run the MCP endpoint over standard input and output. |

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
