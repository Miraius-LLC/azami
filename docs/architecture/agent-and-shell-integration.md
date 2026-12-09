# Agent and shell integration

This design describes the planned setup flow and agent integrations.
See the [README](../../README.md#try-it) for commands available in the
current development build.

## One executable

Install and update a single `azami` executable. Run the central service
with `azami server` and the node worker with `azami worker`. The same
executable will also provide the Web UI and the planned MCP endpoint.

## Provider usage limits

The Worker reports a provider usage limit only when the runtime
explicitly rejects a request in the current agent session. A structured
Herdr observation qualifies when it carries that rejection and
identifies the affected session. Silence, timeouts, and account-level
usage alone leave the reason unknown. Account usage may supplement
evidence of a rejection.

The server records the Member as blocked for a provider usage limit
and exposes the notice through ledger-backed status or inbox. A pushed
notice can supplement that record. When the provider supplies a
resume time, the server retains the original display text and an
absolute timestamp when the time can be resolved.

## CLI, skills, and MCP

The CLI is the primary interface for agents. azami skills teach agents
when and how to use it. Providers that use MCP can register the
[planned endpoint](../../openspec/changes/define-mcp-tools/specs/mcp-tools/spec.md)
when the tools ship after v0.0.2.

Set up each node where Claude Code or Codex runs. Interactive `azami setup`
will offer to install the skills and, once available, register MCP with
the chosen provider.
Run setup non-interactively with flags or a TOML file to make those same
choices in automation and CI. The node running setup applies the changes
locally.

Use the same install verbs when managing these targets individually.
The planned `azami install skills` and `azami uninstall skills` manage
local skills. The MCP design uses `azami install mcp` and
`azami uninstall mcp` to manage registration once the tools ship. Both bundled integrations follow the
executable's version. The first run of a new version reconciles them.
[ADR 0006](../adr/0006-plugins.md) defines the installation and update lifecycle.

## Delivery receipt hooks

Run `azami install hooks` on the Worker node to register the prompt
submission handler for Claude Code and Codex. Installation preserves
existing user settings and other handlers. Running it again leaves a
matching handler in place. Review and trust the new hook in Codex
through its normal hook controls.

The handler receives the prompt through provider standard input. It
forwards only the trailing Delivery frame and the observed session
identifier over the Worker's owner-only Unix socket. Ordinary prompts
produce no report. Missing Worker connectivity or a rejected report
leaves the prompt and its outcome untouched. The Worker sends the token
digest to the server using its enrolled Worker connection. The server
must match its saved Delivery binding before recording `turn_started`.

## Shell startup and completion

Shell startup files stay untouched by default. Homebrew and mise manage
PATH, and the Homebrew formula ships completions. Interactive `azami setup`
asks whether to add PATH and completion to the detected zsh or bash startup
file. The default answer is **No**. Consent adds a marked block to
`~/.zshrc` or `~/.bashrc`. Repeated setup updates the same block. azami's
uninstall flow can remove the block. Non-interactive setup requires
`--modify-shell-rc` to edit a startup file.

Run `azami completion zsh` or `azami completion bash` to print completion
code to standard output. The top-level `completion` command is easy to find
if you already use completion commands in tools such as `gh` or `kubectl`.
Top-level help lists the verbs agents use most often first and places
`completion` in the administration group. Static completion for subcommands
and flags comes from the same clap command definition as help.

Run `azami doctor` to check PATH and completion and see how to fix any
problems. See [CLI conventions](../conventions/cli.md#setup-and-remote-access)
for setup and remote access.

## Planned first-run flow

1. With azami installed, run `azami setup` on the node where your agent runs.
2. Choose your provider and let setup install the azami skills and register
   MCP when available. Keep the default **No** at the shell prompt to leave your startup
   file as it is, or opt in to let setup configure it for you.
3. Run `azami doctor` to check that the shell can find azami and that
   completion is available. Your agent can use the CLI for azami operations
   and use MCP through the registered provider when available.

## Herdr Formation picker

The bundled Herdr plugin's planned picker starts a Formation Run from a
definition and manages seating in a running Run. It presents pane activity
from the server's Worker observation view and shows Role choices in Herdr.
It applies the confirmed choices through the server's Run interface using
the observation revisions of affected bindings. See the
[Herdr Formation picker design](../../openspec/changes/add-herdr-formation-picker/design.md).

## Open questions

- Which uninstall invocation removes the shell startup block?
