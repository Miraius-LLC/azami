<div align="center">

<img src="./assets/brand/azami-logo.png#gh-light-mode-only" alt="Azami: formation-first orchestration" width="480">
<img src="./assets/brand/azami-logo-dark.png#gh-dark-mode-only" alt="Azami: formation-first orchestration" width="480">

<hr>

[![Rust](https://img.shields.io/badge/language-Rust-orange?logo=rust)](./rust-toolchain.toml)
[![Workspace](https://img.shields.io/badge/workspace-Cargo-blue)](./Cargo.toml)
[![OpenSpec](https://img.shields.io/badge/OpenSpec-specs%20and%20changes-2ea44f)](./openspec/)
[![ADR](https://img.shields.io/badge/ADR-decisions-informational)](./docs/adr/)
[![License](https://img.shields.io/badge/license-MIT-green)](./LICENSE)

</div>

[Azami](https://github.com/Miraius-LLC/azami) is an open-source project for
coordinating Claude Code and Codex agents across machines. A coordinator
assigns bounded work through one self-hosted server, with a Worker on each
machine. A reusable Formation file defines team roles and work defaults.
Use the CLI directly or add the optional [Herdr integration](plugins/herdr/README.md)
for terminal workspaces and the Formation picker.

<a id="try-it"></a>

## Quick start

1. [Install a compatible Azami build](docs/getting-started.md#install-azami). Then [register with an existing HTTPS server](docs/getting-started.md#register-with-a-live-approval-code)
   or [try a local SQLite server](docs/getting-started.md#try-a-local-sqlite-server).
2. [Check your Worker and seat from the CLI](docs/getting-started.md#start-with-the-cli).
3. [Create a Team and finish a Task](docs/getting-started.md#create-a-team-and-finish-a-task). With Herdr, you can also [seat Codex Members from the Picker](plugins/herdr/README.md) before their conversations start.

## One Formation across many machines

Seat agents on several machines in one Formation Team. A coordinator can
assign work to Members on other machines and read their Reports from the
same Team. The server stores Team history in SQLite or PostgreSQL. To add a
machine, enroll and connect a Worker. On eligible routes, the Worker
delivers Messages, Tasks, and Reports to local agent panes.

<img src="./docs/assets/readme/formation-topology-light.svg#gh-light-mode-only" alt="One central Azami server keeps a shared history for a coordinator and Members on separate machines. Each machine has a Worker that connects over direct TLS and delivers Messages to eligible local agent panes." width="840">
<img src="./docs/assets/readme/formation-topology-dark.svg#gh-dark-mode-only" alt="One central Azami server keeps a shared history for a coordinator and Members on separate machines. Each machine has a Worker that connects over direct TLS and delivers Messages to eligible local agent panes." width="840">

In one [two-machine trial](docs/experiments/formation/live-formation-with-server-replacement.md),
both Workers reconnected after the server was replaced, and the
coordinator read both Reports. Workers also reconnected in a
[separate VM reboot trial](docs/release/v0-0-2.md#live-vm-acceptance).

Use `azami message list` to check whether a Message is waiting for the
recipient to connect, was handed off, or has evidence of a turn starting.
Codex can accept a Message into its queue before the conversation starts
reading it.

Bring agents on your organization's machines at different sites into
one Formation. You can also seat agents on machines that host development
or production environments, or divide a large project across machines.

## How a Formation works

A Team is one execution of a Formation. Its coordinator is a Member seated
in the Role that assigns work and receives reports.

On each machine, the Worker verifies eligible local agent sessions.
It sends Messages directly to eligible Codex and Claude Code sessions and
records the reason when it detects a condition that prevents Delivery. In
an ordinary terminal, Azami follows a verified `/clear` in the same Claude
Code process and window. See the
[conversation recovery guide](docs/seated-run-commands.md#switching-claude-code-conversations).
A Claude Code session started with `azami agent create claude` can also
[reopen in the same terminal](docs/architecture/agent-and-shell-integration.md#start-a-fresh-claude-code-conversation-in-the-same-terminal) on macOS or Linux.
See the [v0.0.2 acceptance results](docs/release/v0-0-2.md#single-host-acceptance-results)
for live Receipt and recovery evidence.

On macOS and Linux, the default `azami agent create codex` opens the standard
Codex interface. Use the seated CLI to list Tasks and submit Results.

On Windows 11 x64, an enrolled Worker supports
[manual Tasks in an owned Codex conversation](docs/architecture/agent-and-shell-integration.md#manual-tasks-in-an-owned-codex-conversation).
The Worker can [start automatically at sign-in](docs/getting-started.md#start-the-worker-at-sign-in-on-windows).
See the [Windows seating requirements](docs/getting-started.md#open-codex-for-seating).
The Member can receive Messages, list Tasks, and submit Results from the
conversation. Starting work automatically in an ordinary Windows terminal
is still a release goal.
Use the seated CLI from that conversation, or ask Codex to use the
`task_list` and `task_result` MCP tools.
Use matching development builds while the Windows release package is being
qualified.

<img src="./docs/assets/readme/worker-machine-light.svg#gh-light-mode-only" alt="A Worker observes Claude Code and Codex Member windows and delivers Messages to eligible sessions. Receipt hooks report turn starts where supported." width="840">
<img src="./docs/assets/readme/worker-machine-dark.svg#gh-dark-mode-only" alt="A Worker observes Claude Code and Codex Member windows and delivers Messages to eligible sessions. Receipt hooks report turn starts where supported." width="840">

The server replays recorded Team Events to recover the Team's history after
a restart. The pre-release checks exercise both Ledger backends. See the
[v0.0.2 release record](docs/release/v0-0-2.md#second-machine-acceptance-status)
for direct TLS acceptance by database and placement.

## A Formation makes team roles explicit

A Formation file defines Roles and names the coordinator in TOML. Check it
in with your project so the team can review and reuse the definition.

Start with the [minimal Formation file](docs/formation-file.md#minimal-example).
The same guide covers additional Roles, suggested Task settings, and
validation rules.

See the [documentation index](docs/README.md) for more guides and design references.

## Contributing

See [Contributing](CONTRIBUTING.md) to prepare a checkout, run the checks, and
open a pull request. By participating, you agree to our
[Code of Conduct](CODE_OF_CONDUCT.md).

## Security

See [Security](SECURITY.md) to report a vulnerability privately.
