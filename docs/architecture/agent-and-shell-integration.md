# Agent and shell integration

See the [README quick start](../../README.md#quick-start) for the v0.0.2
build and CLI entry points. This document describes the available agent
integration and the planned setup flow.

## One executable

Install and update a single `azami` executable. Run the central service
with `azami server` and the Worker on a Node with `azami worker`. The
[application boundaries](../adr/0002-layout-and-boundaries.md#one-executable)
describe the planned Web UI and MCP surfaces.

## Provider usage limits

This is planned after v0.0.2. See the
[quota notice decision](../experiments/decisions/worker-message-delivery.md#quota-notices-after-v002)
for scope and evidence rules.

The planned notice would expose the Member's blocked state through status
or inbox. When a provider supplies a resume time, the design retains
the original display text and an absolute timestamp when resolvable.

## CLI, skills, and MCP

The CLI is the v0.0.2 interface for agents. See
[Agent-first interface](../conventions/cli.md#agent-first-interface)
for the command conventions. Use `azami install hooks` and
`azami uninstall hooks` to manage Delivery Receipt hooks.

Interactive provider setup, skill installation, and MCP registration are
planned. See [ADR 0006](../adr/0006-plugins.md#installation-and-updates)
for the installation and update lifecycle and the
[MCP specification](../../openspec/changes/define-mcp-tools/specs/mcp-tools/spec.md)
for the deferred tools.

## Delivery receipt hooks

Run `azami install hooks` on the Worker node to register the prompt
submission handler for Claude Code and Codex. Installation preserves
existing user settings and other handlers. Running it again leaves a
matching handler in place. Review and trust the new hook in Codex
through its normal hook controls.

Run `azami uninstall hooks` to remove the Azami receipt handlers. Removal preserves
other hooks and setting values, including edits made after installation.
The JSON formatting and key order may change. Both commands validate the
two settings files before writing either one. They reject malformed
settings and commands whose ownership is ambiguous.
Each changed file is updated atomically. Azami's install and uninstall
commands use a persistent per-file lock to serialize their writes. If another
Azami command holds the lock, or the final comparison detects changed settings,
Azami reports `hook_settings_conflict` and preserves the contested file. Retry
after the competing update finishes. If the other provider was already updated,
the diagnostic identifies the partial result. Editors that do not use this lock
can still change a file during the update, so finish editing before running
either command.

The handler receives the prompt through provider standard input. It
forwards only the trailing Delivery frame and the observed session
identifier over the Worker's owner-only Unix socket. Ordinary prompts
produce no report. Missing Worker connectivity or a rejected report
leaves the prompt and its outcome untouched. The Worker sends the token
digest to the server using its enrolled Worker connection. The server
must match its saved Delivery binding before recording `turn_started`.

## Claude Code native input on macOS

Herdr's Claude Code integration must report a native Claude session
for the pane. The Worker and Claude Code must run as the same OS user.
Claude Code must expose its PID-named session socket in the provider's
default private socket directory, owned by that user.

Before sending input, the Worker rechecks the pane, native session,
process start time, and socket peer. If any information is missing or has
changed, the Worker defers delivery without writing input.

## Shell startup and completion

v0.0.2 has no shell startup editor, completion generator, or `doctor`
command. Use the [getting-started guide](../getting-started.md) to build and
run the executable, and [credential storage](../configuration.md#keep-credentials-separate)
to configure access.

The setup design leaves shell startup files untouched by default. It
proposes an opt-in, managed block for zsh and bash, with an explicit flag for
non-interactive setup. See the
[planned shell integration conventions](../conventions/cli.md#shell-integration)
for command names and consent behavior.

## Planned first-run flow

The proposed setup installs local skills for the chosen provider, registers
MCP when available, and offers a shell startup change. A planned
`azami doctor` would diagnose PATH and completion. The
[v0.0.3 roadmap](../roadmap/v0-0-3.md#user-interaction-and-policy)
tracks completion work.

## Herdr Formation picker

The bundled Herdr plugin's planned picker starts a Formation Run from a
definition and manages seating in a running Run. It presents pane activity
from the server's Worker observation view and shows Role choices in Herdr.
It applies the confirmed choices through the server's Run interface using
the observation revisions of affected bindings. v0.0.2 uses the CLI for
observing panes and applying Seating plans. See the
[Herdr Formation picker design](../../openspec/changes/add-herdr-formation-picker/design.md).

## Open questions

- Which uninstall invocation removes the shell startup block?
