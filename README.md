<div align="center">

<img src="./assets/brand/azami-logo.png#gh-light-mode-only" alt="Azami: formation-first orchestration" width="480">
<img src="./assets/brand/azami-logo-dark.png#gh-dark-mode-only" alt="Azami: formation-first orchestration" width="480">

<hr>

[![Rust](https://img.shields.io/badge/language-Rust-orange?logo=rust)](./rust-toolchain.toml)
[![Workspace](https://img.shields.io/badge/workspace-Cargo-blue)](./Cargo.toml)
[![OpenSpec](https://img.shields.io/badge/OpenSpec-specs%20and%20changes-2ea44f)](./openspec/)
[![Develop CI](https://img.shields.io/badge/CI-develop-blue)](./.github/workflows/ci-develop.yml)
[![ADR](https://img.shields.io/badge/ADR-decisions-informational)](./docs/adr/)
[![License](https://img.shields.io/badge/license-MIT-green)](./LICENSE)

</div>

[Azami](https://github.com/Miraius-LLC/azami) is an open-source project for
coordinating Claude Code and Codex agents across machines. A coordinator
assigns bounded work through one self-hosted server, with a Worker on each
machine. Agents run in panes in Herdr, a terminal workspace manager. A
reusable Formation file defines team roles and work defaults.

<a id="try-it"></a>

## Quick start

1. Use matching Server, Worker, and CLI builds. Choose where to start. [Register with an existing HTTPS server](docs/getting-started.md#register-with-a-live-approval-code)
   or [try a local SQLite server](docs/getting-started.md#try-a-local-sqlite-server).
2. [Assign two agent panes to Team roles](docs/getting-started.md#seat-the-panes).
3. [Send one Task and read the Result](docs/getting-started.md#send-one-task-and-read-the-result).

## One Formation across many machines

Seat agents on several machines in one Formation Team. A coordinator can
assign work to Members on other machines and read their Reports from the
same Team. The server stores Team history in SQLite or PostgreSQL. To add a
machine, enroll and connect a Worker. On eligible routes, the Worker
delivers Messages to local agent panes.

<img src="./docs/assets/readme/formation-topology-light.svg#gh-light-mode-only" alt="One central Azami server keeps a shared history for a coordinator and Members on separate machines. Each machine has a Worker that connects over direct TLS and delivers Messages to eligible local agent panes." width="840">
<img src="./docs/assets/readme/formation-topology-dark.svg#gh-dark-mode-only" alt="One central Azami server keeps a shared history for a coordinator and Members on separate machines. Each machine has a Worker that connects over direct TLS and delivers Messages to eligible local agent panes." width="840">

In one [two-machine trial](docs/experiments/formation/live-formation-with-server-replacement.md),
both Workers reconnected after the server was replaced, and the
coordinator read both Reports. Workers also reconnected in a
[separate VM reboot trial](docs/release/v0-0-2.md#live-vm-acceptance).

Use the recorded Receipts to check whether an agent received a Message or
started a turn, when that evidence is available.

Bring agents on your organization's machines at different sites into
one Formation. You can also seat agents on machines that host development
or production environments, or divide a large project across machines.

## How a Formation works

A Team is one execution of a Formation. Its coordinator is a Member seated
in the Role that assigns work and receives reports.

On each machine, the Worker observes the agent sessions in Herdr panes.
It sends Messages directly to eligible Codex and Claude Code sessions and
records the reason when it detects a condition that prevents Delivery. In
stock Claude Code, a switch can leave the earlier seat visible, and that
display alone cannot confirm the current conversation. Follow the
[checks before switching conversations](docs/seated-run-commands.md#switching-claude-code-conversations).
See the [v0.0.2 acceptance results](docs/release/v0-0-2.md#single-host-acceptance-results)
for live Receipt and recovery evidence.

On Windows 11 x64, an enrolled foreground Worker supports
[manual Tasks in an owned Codex conversation](docs/architecture/agent-and-shell-integration.md#manual-tasks-in-an-owned-codex-conversation).
A coordinator on Linux or macOS seats the Windows Member. The Member
lists assigned Tasks and submits Results from the conversation.

<img src="./docs/assets/readme/worker-machine-light.svg#gh-light-mode-only" alt="A Worker observes Herdr panes containing Claude Code and Codex Members and delivers Messages to eligible sessions. Agent hooks return turn-start evidence to the Worker." width="840">
<img src="./docs/assets/readme/worker-machine-dark.svg#gh-dark-mode-only" alt="A Worker observes Herdr panes containing Claude Code and Codex Members and delivers Messages to eligible sessions. Agent hooks return turn-start evidence to the Worker." width="840">

The server replays recorded Team Events to recover the Team's history after
a restart. CI exercises both Ledger backends. See the
[v0.0.2 release record](docs/release/v0-0-2.md#second-machine-acceptance-status)
for direct TLS acceptance by database and placement.

## A Formation makes team roles explicit

A Formation file defines Roles and names the coordinator in TOML. Check it
in with your project so the team can review and reuse the definition.

### A minimal example

This file defines one role and names it as the coordinator. See the
[Formation file guide](docs/formation-file.md) for additional Roles,
suggested Task settings, and validation rules.

```toml
version = 1
id = "solo-review"
coordinator = "lead"

[[roles]]
id = "lead"
```

See the [documentation index](docs/README.md) for more guides and design references.

## Contributing

See [Contributing](CONTRIBUTING.md) to prepare a checkout, run the checks, and
open a pull request. By participating, you agree to our
[Code of Conduct](CODE_OF_CONDUCT.md).

## Security

See [Security](SECURITY.md) to report a vulnerability privately.
