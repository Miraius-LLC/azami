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

## A Formation makes team roles explicit

A Formation is a TOML file that defines roles, names a coordinator, and can
set defaults for assigned work. Check it in with your project so the team can
review and reuse the same definition.

The development preview includes the Formation parser and a server that can
start with a local SQLite database. Starting a Formation from the CLI,
connecting Workers, serving MCP, and the Web UI are planned.

<a id="try-it"></a>

## Quick start

Follow the [source build prerequisites](docs/getting-started.md#build-from-source).
From the checkout root, run:

```sh
cargo build --locked --package azami
```

Cargo builds the CLI at `target/debug/azami` using the locked dependencies.
[Start a local server and check readiness](docs/getting-started.md#start-a-local-server)
to try it with SQLite.

The server checks the ledger schema and applies eligible migrations before
reporting ready. For explicit migrations, use `azami server migrate` with
the same database settings. A remote API listener requires TLS and bearer
authentication. See [Server deployment](docs/operations/server.md) for
configuration and the Compose reference.

If you have access to [GitHub Releases](https://github.com/Miraius-LLC/azami/releases),
download the archive and matching SHA-256 checksum for your platform.
[Verify the archive](docs/release.md#release-assets), extract it, and place
`azami` in a directory already on your `PATH`.

### A minimal example

This file defines one role and names it as the coordinator. See the
[Formation file guide](docs/formation-file.md) for additional roles, work
defaults, and validation rules.

```toml
version = 1
id = "solo-review"
coordinator = "lead"

[[roles]]
id = "lead"
```

See the [documentation index](docs/README.md) for more guides and design
references.

## Contributing

See [Contributing](CONTRIBUTING.md) to prepare a checkout, run the checks, and
open a pull request. By participating, you agree to our
[Code of Conduct](CODE_OF_CONDUCT.md).

## Security

See [Security](SECURITY.md) to report a vulnerability privately.
