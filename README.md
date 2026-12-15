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
assigns bounded work to agents in Herdr panes through one self-hosted
server, with a Worker on each machine. A reusable Formation file defines
team roles and work defaults.

Azami is pre-1.0. Commands and configuration may change between releases.
[Quick start](#quick-start) uses a local SQLite server and one agent in a
Herdr pane on the same machine.

## One Formation across many machines

Seat agents on several machines in one Formation Team. A coordinator can
assign work to Members on other machines and read their Reports from the
same Team. A single central Azami server keeps the Team Ledger. To add a
machine, enroll and connect a Worker. Each Worker delivers Messages to
agent panes on its own machine.

<img src="./docs/assets/readme/formation-topology-light.svg#gh-light-mode-only" alt="One central Azami server keeps a shared Ledger for a coordinator and Members on separate machines. Each machine has a Worker that connects over direct TLS and delivers Messages to local agent panes." width="840">
<img src="./docs/assets/readme/formation-topology-dark.svg#gh-dark-mode-only" alt="One central Azami server keeps a shared Ledger for a coordinator and Members on separate machines. Each machine has a Worker that connects over direct TLS and delivers Messages to local agent panes." width="840">

In a [live Formation across two machines](docs/experiments/formation/live-formation-with-server-replacement.md),
a coordinator assigned work to two Members, including Codex on the other
machine, and read both Reports after replacing the server. Readiness
returned 9.00 seconds after the stop request, including backup. All
18 Events and 29 Ledger rows compared for the Team matched across the
switch. Both Workers reconnected without intervention in that trial and
in a [separate VM reboot trial](docs/release/v0-0-2.md#live-vm-acceptance).

Inspect recorded Receipts for each Delivery, including turn-start
evidence when available. Choose SQLite or PostgreSQL for the Ledger.

Bring agents on your organization's machines at different sites into
one Formation. You can also seat agents on machines that host development
or production environments, or divide a large project across machines.

## How a Formation works

A Team is one execution of a Formation. Its coordinator is a Member seated
in the Role that assigns work and receives reports.

On each machine, the Worker observes the agent sessions in Herdr panes.
It uses native input for verified Codex and Claude Code sessions when
an eligible route is available, and records a deferral when none is available.
See the [v0.0.2 acceptance results](docs/release/v0-0-2.md#single-host-acceptance-results)
for live Receipt and recovery evidence.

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

<a id="try-it"></a>

## Quick start

These instructions target the Stage 1 Team CLI cutover, integrated with its
matching executable. Earlier `0.0.3-dev` builds also use different commands;
check the embedded commit and `azami team create --help` before proceeding.
Move to v0.0.3 with a fresh Ledger and matching server, Worker, and CLI builds.
Use the [cutover guide](docs/operations/upgrade-v0-0-3.md) to archive your old deployment.
For an installed v0.0.2 release, follow the
[v0.0.2 guide](https://github.com/Miraius-LLC/azami/blob/v0.0.2/docs/getting-started.md).

1. [Check the prerequisites](docs/getting-started.md#before-you-start),
   then [install Azami](docs/getting-started.md#install-azami) from a release
   archive or build it from source.
2. [Start a local server and connect a Worker](docs/getting-started.md#start-a-local-server).
   Then [create a Team](docs/getting-started.md#create-a-team)
   with an agent in a Herdr pane.
   Claude Code panes in bypass permissions mode require approval for each Delivery by default. See [Claude Code Delivery options](docs/architecture/agent-and-shell-integration.md#claude-code-native-delivery-approval).
3. Set up [Worker automatic startup](docs/getting-started.md#start-the-worker-automatically),
   [server automatic startup](docs/getting-started.md#start-the-server-automatically),
   and [agent skills](docs/getting-started.md#install-agent-skills).
   Follow the [reboot checklist](docs/getting-started.md#check-after-a-reboot).
4. To expand your setup, [add a Worker on another machine](docs/operations/server.md#connect-a-worker-on-another-machine)
   or [use PostgreSQL 19](docs/operations/server.md#start-with-postgresql).

See the [documentation index](docs/README.md) for more guides and design
references.

## Contributing

See [Contributing](CONTRIBUTING.md) to prepare a checkout, run the checks, and
open a pull request. By participating, you agree to our
[Code of Conduct](CODE_OF_CONDUCT.md).

## Security

See [Security](SECURITY.md) to report a vulnerability privately.
