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

To remove Azami, follow the [uninstall steps](docs/getting-started.md#uninstall-azami)
before removing the executable.

## One Formation across many machines

Enroll a Worker on each machine to seat agents in one Team. The Server
stores Team history in SQLite or PostgreSQL 19.

<img src="./docs/assets/readme/formation-topology-light.svg#gh-light-mode-only" alt="One central Azami server keeps a shared history for a coordinator and Members on separate machines. Each machine has a Worker that connects over direct TLS and delivers Messages to eligible local agent panes." width="840">
<img src="./docs/assets/readme/formation-topology-dark.svg#gh-dark-mode-only" alt="One central Azami server keeps a shared history for a coordinator and Members on separate machines. Each machine has a Worker that connects over direct TLS and delivers Messages to eligible local agent panes." width="840">

In one [two-machine trial](docs/experiments/formation/live-formation-with-server-replacement.md),
both Workers reconnected after the server was replaced, and the
coordinator read both Reports. Workers also reconnected in a
[separate VM reboot trial](docs/release/v0-0-2.md#live-vm-acceptance).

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

The Server recovers Team history from its Ledger on restart. See the
[release criteria](docs/roadmap/v0-0-3.md#completion-criteria) for the checks.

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
