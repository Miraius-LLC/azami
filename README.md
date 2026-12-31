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
coordinating Claude Code, Codex, and Antigravity CLI from the terminals you
already use. Assign a Task, follow its delivery, and read the Member's Result in a shared Team
history. One self-hosted Server keeps that history, and a Worker on each
machine connects its local agent conversations. Reuse a Formation file to
define Team Roles and Task defaults. Use the CLI directly or add the optional
[Herdr integration](plugins/herdr/README.md) for terminal workspaces and seating.

<a id="try-it"></a>

## Quick start

Follow [Getting started](docs/getting-started.md#start-with-the-cli) to
install Azami, connect to a Server or start a local trial, and read the
Result of your first Task. It includes the Windows client requirements.

[Antigravity CLI seating](docs/getting-started.md#open-antigravity-cli-for-seating)
supports ordinary windows on macOS and Linux through the CLI or Herdr
Picker. Testing with the real Antigravity CLI on Linux is pending.

## One Formation across many machines

Enroll a Worker on each machine to seat agents in one Team. The Server
stores Team history in SQLite or PostgreSQL 19.

<img src="./docs/assets/readme/formation-topology-light.svg#gh-light-mode-only" alt="One central Azami server keeps a shared history for a coordinator and Members on separate machines. Each machine has a Worker that connects over direct TLS and delivers Messages to eligible local agent panes." width="840">
<img src="./docs/assets/readme/formation-topology-dark.svg#gh-dark-mode-only" alt="One central Azami server keeps a shared history for a coordinator and Members on separate machines. Each machine has a Worker that connects over direct TLS and delivers Messages to eligible local agent panes." width="840">

In one [two-machine trial](docs/experiments/formation/live-formation-with-server-replacement.md),
both Workers reconnected after the server was replaced, and the
coordinator read both Reports. Workers also reconnected in a
[v0.0.2 VM reboot trial](docs/release/v0-0-2.md#live-vm-acceptance).

See [Message status](docs/conventions/cli.md#team-messages) for the
difference between waiting, input acceptance, and a confirmed start.

## How a Formation works

A Team is one execution of a Formation. Its coordinator is a Member seated
in the Role that assigns work and receives reports.

The Worker verifies eligible local agent sessions before delivering work.
See [Open Codex for seating](docs/getting-started.md#open-codex-for-seating)
and [conversation recovery](docs/seated-run-commands.md#switching-claude-code-conversations).

<img src="./docs/assets/readme/worker-machine-light.svg#gh-light-mode-only" alt="A Worker observes Claude Code and Codex Member windows and delivers Messages to eligible sessions. Receipt hooks report turn starts where supported." width="840">
<img src="./docs/assets/readme/worker-machine-dark.svg#gh-dark-mode-only" alt="A Worker observes Claude Code and Codex Member windows and delivers Messages to eligible sessions. Receipt hooks report turn starts where supported." width="840">

The Server recovers Team history from its Ledger on restart.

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
