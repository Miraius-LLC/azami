# Getting started

Build the development preview from source and start a local azami server. You
will check that it starts and opens a SQLite ledger, the database used to
record azami events. The preview does not yet run Formations from the CLI or
provide the Worker, MCP endpoint, or Web UI.

## Build from source

Install Git, Rust through rustup, and a native linker. Clone the repository,
check out `develop`, and run these commands from the checkout root. Cargo uses
the toolchain in [rust-toolchain.toml](../rust-toolchain.toml) and the dependency
versions in the lockfile.

```sh
cargo build --locked --package azami
target/debug/azami --version
```

The second command prints the version of the executable you just built.

## Start a local server

From the checkout root, create a local configuration and start the server in
the foreground:

```sh
mkdir -p target/azami-preview
cat > target/azami-preview/server.toml <<'TOML'
listen = "127.0.0.1:7420"
health_port = 7421
database_url = "sqlite://target/azami-preview/azami.db?mode=rwc"
TOML
target/debug/azami server --config target/azami-preview/server.toml
```

The server creates the SQLite file if needed, checks the ledger schema, and
applies eligible migrations at startup. From a second terminal at the
checkout root, check whether the server is ready and can reach its ledger:

```sh
target/debug/azami server --config target/azami-preview/server.toml --check-ready
```

A successful check exits with status 0. If the ledger becomes unavailable
after startup, the check fails and can succeed again when the ledger is
reachable. Press Ctrl+C in the first terminal to stop the server. The database
stays in `target/azami-preview/`.

See [Server deployment](operations/server.md) for remote access, PostgreSQL,
and migrations. To explore how agent roles and work defaults are defined, see
the [Formation file guide](formation-file.md).
