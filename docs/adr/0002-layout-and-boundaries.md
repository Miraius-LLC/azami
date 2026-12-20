# 0002 — Repository layout and dependency boundaries

## Context

[ADR 0001](0001-architecture.md) sets the initial architecture for Azami.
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

Install one `azami` executable. The `azami server start` and `azami worker start`
subcommands start the central server and the Worker, respectively.
The same executable will serve the Web UI through the server and
provide an MCP endpoint over standard input and output when those surfaces
ship. Both remain planned as of v0.0.2.

`apps/cli`, `apps/server`, `apps/worker`, and `apps/mcp` are libraries
with the dependency boundaries below. Only the thin `azami` binary crate
in `apps/azami` may depend on all four. It connects the application libraries,
the web UI, and bundled plugins.

### Application surfaces and packages

| Crate | Responsibility |
| --- | --- |
| `apps/azami` | Assemble the executable and wire the available application surfaces and bundled providers. |
| `apps/cli` | Present command-line operations. Hosts the planned interactive picker. |
| `apps/mcp` | Reserved for exposing central server operations as MCP tools. |
| `apps/server` | Own the central API, authenticated request and Worker connection boundaries, and observation projection. |
| `apps/web` | Reserved for presenting central server data and operations through the Web UI. |
| `apps/worker` | Maintain the Node's connection and carry out local observations, evidence collection, and delivery for the server. |
| `packages/agent-runtime` | Define and validate agent runtime descriptors. |
| `packages/application` | Run authenticated Formation use cases and coordinate domain transitions, persistence, and hooks. |
| `packages/client` | Call the central server through `packages/protocol` with the origin, credential, and call budget supplied by the client surface. |
| `packages/config` | Define typed settings and resolve their precedence, locks, and provenance. |
| `packages/core` | Execute internal hooks through the public plugin contract. |
| `packages/i18n` | Select a presentation language and render caller-supplied Fluent catalogs. |
| `packages/message` | Define reusable text handoff and read-only evidence lookup contracts without workspace dependencies. |
| `packages/origin` | Validate the central server origin for settings and transport without pulling in either. |
| `packages/plugin` | Define the public hook, host-service, and versioned wire contracts. |
| `packages/protocol` | Define and generate the central API types, services, and protocol versions. |
| `packages/storage` | Provide transactions and SQLite or PostgreSQL adapters for the deployment's single database. |
| `domain/formation` | Own the pure Formation vocabulary, models, and invariants. |
| `plugins/herdr` | Implement Herdr I/O and register the bundled startup action. The UI manifest is planned. |

[ADR 0005](0005-storage-and-speed.md#storage-boundary) defines the storage
boundary and PostgreSQL support requirements. [ADR 0006](0006-plugins.md)
defines plugin compatibility and lifecycle. [ADR 0008](0008-separate-formation-from-integration.md)
defines a separate integration domain for a future phase.

### Worker modules

Use separate Worker modules for these responsibilities as they are implemented.

| Module responsibility | Work owned |
| --- | --- |
| Connection | Maintain enrollment, reconnects, the connection generation, and the Worker lease. |
| Observations | Normalize provider snapshots and updates for the server projection. |
| Member authorization | Verify pane-to-session bindings locally and relay the evidence for server-issued tokens. |
| Repository reads | Obtain requested Git facts and return their provenance. |
| Delivery | Select eligible routes, submit through the runtime or provider, and report receipt evidence. |

The provider owns native terminal I/O. The server owns authorization
decisions and durable Formation state.

### CLI and picker

The CLI command handlers use the server's projections and Team commands
through the shared client. The planned picker uses the same boundary. Command handlers own arguments and
terminal output. The picker owns its editable draft, keyboard input, and
confirmation. The design provides a CLI entry point for the picker. Each
uses shared client operations directly, without importing the other's
handlers or view resolution. The server decides whether a submitted
command can update a Team.

### Configuration consumers

The resolver checks settings against their schema and applies precedence
and locks. It returns values with their origins. The consuming operation
decides whether those values and the current facts allow work to proceed.
For example, verification decides whether a required full-suite entry
point is available from the repository. Team commands own authorization
and use the application and domain to apply state transitions.

### Workspace dependency rules

The [workspace dependency rules](../../xtask/src/main.rs) in
`DEPENDENCY_RULES` define the allowed direct workspace dependencies.
The workspace check validates declared direct Cargo edges, including build,
development, optional, and target-specific dependencies. The `azami`
assembly binary wires the product libraries together.

Calls from client surfaces flow through the shared client to the central
API. The CLI, MCP, Web UI, and Worker cannot reach the server's application
or storage crates, even through intermediate packages. The CLI and Worker
may depend on `packages/config` to resolve their settings. The Worker may
also depend on `packages/agent-runtime` for runtime definitions and on
`packages/message` for handoff contracts. The Worker uses the public plugin
API, and the bundled Herdr provider depends only on that API among
workspace crates. The server calls application use cases
and storage through their declared boundaries. The workspace check
rejects every dependency path from the API server to `packages/i18n`.
The configuration and client crates share origin validation through the
leaf crate `azami-origin`. The Formation domain keeps transport, storage,
and terminal integration outside its boundary.

### Initial priority

Build the core Formation capabilities first, prioritizing agent
orchestration and agent-to-agent messaging.
[ADR 0018](0018-keep-azami-independent-of-host-plugins.md) keeps them
usable without a host plugin.
