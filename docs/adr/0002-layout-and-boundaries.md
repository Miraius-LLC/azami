# 0002 — Repository layout and dependency boundaries

## Context

[ADR 0001](0001-architecture.md) sets the initial architecture for azami.
This ADR defines the repository layout and responsibility boundaries.

The central API routes requests through shared Formation use cases so that
each surface can reuse the same coordination and authorization. Client
applications use the API to stay independent of application internals and
database access. Keeping the domain free of transport, storage, and terminal
dependencies lets every surface reuse the same pure models and rules.

## Decision

### Repository layout

| Top-level directory | Responsibility |
| --- | --- |
| `apps/` | The central API and the applications that call it |
| `assets/` | Project assets |
| `deploy/` | Compose and other service deployment configuration |
| `docs/` | Documentation and architecture decision records |
| `domain/` | Pure models and rules shared by all surfaces |
| `openspec/` | Specifications and change proposals |
| `packages/` | Application, storage, protocol, client, localization, internal hooks, and the public plugin API |
| `plugins/` | Extensions built against the public plugin API |
| `xtask/` | Workspace automation, including structural checks |

The image definition and its build ignore file live beside the executable
crate under `apps/azami/`. The image uses the repository root as its build
context. The reference Compose file lives at `deploy/compose.yaml`. Keep
systemd units and deployment configuration examples under `deploy/`. The
release process generates the Homebrew formula for a separate tap repository.

### One executable

Install one `azami` executable. The `azami server` and `azami worker`
subcommands start the central server and the Worker, respectively.
`azami mcp` serves MCP over standard input and output. The server serves
the web UI from the same executable.

`apps/cli`, `apps/server`, `apps/worker`, and `apps/mcp` are libraries
with the dependency boundaries below. Only the thin `azami` binary crate
in `apps/azami` may depend on all four. It connects the application libraries,
the web UI, and bundled plugins.

### Application surfaces and packages

The layout below describes the target Formation architecture. The executable
already starts the server, and the workspace includes the Formation domain,
storage adapters, generated protocol bindings, and the public hook contract
used by the bundled Herdr provider. The
client and application boundaries describe where the live API, Worker, MCP,
Web UI, and Worker-side plugin integration belong as they are implemented.

- `apps/server` is the central API. It owns the Formation ledger,
  assignments, and decisions about when to wake agents. It uses
  `packages/config` to read versioned global settings.
- `apps/cli`, `apps/mcp`, `apps/web`, and `apps/worker` are clients of the
  central API. The planned picker is an interactive client interface
  for choosing and starting a Formation and managing its seating.
  It calls the central API with the Operator's client credentials.
- `apps/worker` is a thin daemon running alongside Herdr on a Node. It
  reports pane observations to the server, delivers messages from the
  server to panes, and returns delivery receipts. The Worker loads the
  bundled Herdr provider through the public plugin contract. The server
  makes the Formation decisions.
- `packages/application` implements Formation use cases, evaluates
  authorization, and fires hooks independently of the calling surface.
- `packages/storage` owns the PostgreSQL and SQLite adapters and
  transaction support. Each deployment uses one database. Supabase
  deployments use the PostgreSQL adapter with a direct PostgreSQL
  connection string. [ADR 0005](0005-storage-and-speed.md) defines
  the storage boundary.
- `packages/protocol` defines generated API types and services and
  their protocol versions.
- `packages/client` calls the central API using `packages/protocol`.
  Calling surfaces supply the resolved API origin, call budget, and
  credential. The client is independent of configuration sources and
  layers.
- `packages/config` owns the shared settings schema and resolver. It has
  no workspace dependencies. The server applies its own deployment inputs
  and keeps legacy server credentials at its boundary.
- `packages/i18n` selects the presentation language and renders
  caller-supplied Fluent catalogs. Clients supply resolved configuration
  inputs and own product wording. The package has no workspace dependencies.
  Standalone Rust plugins can use the same library from a release tag as
  described in [ADR 0006](0006-plugins.md#localization-in-standalone-rust-plugins).
- `packages/agent-runtime` owns runtime definitions and their validation.
  It has no workspace dependencies. The Worker and its adapters own live
  session observations and delivery.
- `packages/core` owns the internal hook runtime.
- The `azami-plugin` crate in `packages/plugin` owns the public hook and
  versioned wire contracts,
  with compatibility governed by semantic versioning. Plugins depend only
  on this package among workspace crates. Core has no dependency on plugins.
- `domain/formation` is the Phase 1 domain crate. It holds the pure
  Formation vocabulary, models, and invariants. Application surfaces can
  use it directly. Transport, storage, and terminal integration belong
  outside the domain. [ADR 0008](0008-separate-formation-from-integration.md)
  defines a separate integration domain for a future phase.
- `plugins/herdr` contains both the provider crate loaded by the Worker
  and the Herdr UI manifest. The UI actions call the azami CLI. Ledger
  access stays behind the server API. [ADR 0006](0006-plugins.md) defines
  the plugin contract and lifecycle.

### Workspace dependency rules

The [workspace dependency rules](../../xtask/src/main.rs) in
`DEPENDENCY_RULES` define the allowed direct workspace dependencies.
The workspace check validates declared direct Cargo edges, including build,
development, optional, and target-specific dependencies. The
`azami` assembly binary wires the product libraries together.

The CLI, MCP, Web UI, and Worker clients can depend on the client,
protocol, and domain layers. The CLI, Web UI, and Worker can also depend
on `packages/i18n`. The CLI uses `packages/config` to resolve the display
preference before parsing. The Worker can depend on the public plugin API.
The workspace check rejects every path from the API server to
`packages/i18n`, including paths through other workspace crates.
Application and storage are unreachable from all four clients, including
through intermediate packages. Core executes the hooks registered through
`packages/plugin`. Plugins depend on that contract alone among
workspace crates. The bundled Herdr provider uses it to register its
startup action.

### Initial priority

Build the core Formation capabilities first, prioritizing Herdr
orchestration and agent-to-agent messaging.
