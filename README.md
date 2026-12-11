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
coordinating coding agents. It puts team roles and work defaults in a reusable
file so collaborators can see who does what and what counts as done.

## How a Formation works

A Run is one execution of a Formation. Its coordinator is a Member seated
in the Role that assigns work and receives reports.

Worker machines can connect to a central azami server over direct TLS.
The server is the source of truth for each Run.

<img src="./docs/assets/readme/formation-topology-light.svg#gh-light-mode-only" alt="One central azami server uses PostgreSQL or SQLite for its Ledger. Three example Worker machines connect over direct TLS, with multiple Members on each machine." width="840">
<img src="./docs/assets/readme/formation-topology-dark.svg#gh-dark-mode-only" alt="One central azami server uses PostgreSQL or SQLite for its Ledger. Three example Worker machines connect over direct TLS, with multiple Members on each machine." width="840">

On each machine, the Worker observes the agent sessions in Herdr panes.
It uses native input for verified Codex and Claude Code sessions when
an eligible route is available, and records a deferral when none is available.
See the [v0.0.2 acceptance results](docs/release/v0-0-2.md#single-host-acceptance-results)
for live Receipt and recovery evidence.

<img src="./docs/assets/readme/worker-machine-light.svg#gh-light-mode-only" alt="A Worker observes Herdr panes containing Claude Code and Codex Members and delivers Messages to eligible sessions. Agent hooks return turn-start evidence to the Worker." width="840">
<img src="./docs/assets/readme/worker-machine-dark.svg#gh-dark-mode-only" alt="A Worker observes Herdr panes containing Claude Code and Codex Members and delivers Messages to eligible sessions. Agent hooks return turn-start evidence to the Worker." width="840">

The server records Run Events in the Ledger and replays them to recover
the Run's history after a restart. SQLite and PostgreSQL both support
Formation Ledger reads and writes, and CI exercises both backends. See the
[v0.0.2 release record](docs/release/v0-0-2.md#second-machine-acceptance-status)
for direct TLS acceptance by database and placement.

## A Formation makes team roles explicit

A Formation file defines Roles and names the coordinator in TOML. Check it
in with your project so the team can review and reuse the definition.

### A minimal example

This file defines one role and names it as the coordinator. See the
[Formation file guide](docs/formation-file.md) for additional Roles,
suggested Assignment settings, and validation rules.

```toml
version = 1
id = "solo-review"
coordinator = "lead"

[[roles]]
id = "lead"
```

<a id="try-it"></a>

## Quick start

1. [Install azami](docs/getting-started.md#install-azami) from a release archive
   or build it from source.
2. [Start a local server and connect a Worker](docs/getting-started.md#start-a-local-server).
   Then [start a Formation Run](docs/getting-started.md#start-a-formation-run)
   with an agent in a Herdr pane.
   Claude Code panes in bypass permissions mode require approval for each Delivery by default. See [Claude Code Delivery options](docs/architecture/agent-and-shell-integration.md#claude-code-native-delivery-approval).
3. To expand your setup, [add a Worker on another machine](docs/operations/server.md#connect-a-worker-on-another-machine)
   or [use PostgreSQL 19](docs/operations/server.md#start-with-postgresql).

See the [documentation index](docs/README.md) for more guides and design
references.

## Contributing

See [Contributing](CONTRIBUTING.md) to prepare a checkout, run the checks, and
open a pull request. By participating, you agree to our
[Code of Conduct](CODE_OF_CONDUCT.md).

## Security

See [Security](SECURITY.md) to report a vulnerability privately.
