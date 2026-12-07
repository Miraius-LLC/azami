# Agent and shell integration

This design describes the planned setup flow and agent integrations.
See the [README](../../README.md#try-it) for commands available in the
current development build.

## One executable

Install and update a single `azami` executable. Run the central service
with `azami server` and the node worker with `azami worker`. The server
serves the Web UI. Agent providers launch `azami mcp` from the same
executable and communicate with it over standard input and output.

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

The CLI is the primary interface for agents. azami also exposes tools
through the Model Context Protocol (MCP) for providers that use it. azami
skills teach agents when and how to use the CLI. MCP registration connects
the provider to the `azami mcp` command.

Set up each node where Claude Code or Codex runs. Interactive `azami setup`
offers to install the skills and register MCP with the chosen provider.
Run setup non-interactively with flags or a TOML file to make those same
choices in automation and CI. The node running setup applies the changes
locally.

Use the same install verbs when managing these targets individually.
Run `azami install skills` to install azami's skills and `azami install mcp`
to register MCP. Use `azami uninstall skills` or `azami uninstall mcp` to
remove the corresponding target. Both bundled integrations follow the
executable's version. The first run of a new version reconciles them.
[ADR 0006](../adr/0006-plugins.md) defines the installation and update lifecycle.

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
   MCP. Keep the default **No** at the shell prompt to leave your startup
   file as it is, or opt in to let setup configure it for you.
3. Run `azami doctor` to check that the shell can find azami and that
   completion is available. Your agent can use the CLI for azami operations
   and use MCP through the provider you registered.

## Herdr Formation picker

The bundled Herdr plugin's planned picker starts a Formation Run from a
definition and manages seating in a running Run. It presents pane activity
from the server's Worker observation view and shows Role choices in Herdr.
It applies the confirmed choices through the server's Run interface using
the observation revisions of affected bindings. See the
[Herdr Formation picker design](../../openspec/changes/add-herdr-formation-picker/design.md).

## Open questions

- Which uninstall invocation removes the shell startup block?
