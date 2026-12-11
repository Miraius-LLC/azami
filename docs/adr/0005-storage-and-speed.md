# 0005 — Storage and speed

## Context

An azami deployment coordinates work across multiple nodes. It needs one
durable ledger for that work, a way to upgrade while work is in flight, and
release binaries that run on the supported platforms. The ledger must
capture facts from the first release so later analysis can use them.

## Decision

### Storage boundary

Use one database per deployment. All database access goes through the
adapter interface in `packages/storage`. Use [SQLx] for PostgreSQL and
SQLite. A deployment hosted on Supabase uses the PostgreSQL adapter with
a direct PostgreSQL connection string. This supersedes the separate
Supabase adapter described in [ADR 0001](0001-architecture.md).
Backend-specific SQL, connection pools, and migrations belong in the
storage package. Use Clippy's `disallowed-methods` lint to prevent
creation of SQLx pools outside that package.

[SQLx]: https://github.com/transact-rs/sqlx

### Migrations and version compatibility

Keep versioned database migrations per adapter and verify that supported
upgrades preserve existing ledger data on both backends. Database schema
versions, ledger event schema versions, and wire protocol versions have
separate responsibilities. Readers must handle persisted event versions
that can occur in a supported upgrade. A projection rebuild has the same
requirement as a live read.

Keep the database readable and writable by the preceding compatible
release during replacement. A release that expands an existing ledger
adds tables or nullable columns without rewriting existing rows. It keeps
the compatibility minimum unchanged. Schedule contract changes, such as
dropping a column or activating an unreadable Event version, for a separate
release after older servers are retired. See the
[v0.0.3 migration follow-ups](../roadmap/v0-0-3.md#follow-up-milestones).

For v0.0.2, stop the previous server and start the replacement against
the same ledger. Startup applies declared, bounded additive migrations
in one transaction before reporting ready. PostgreSQL uses lock and
statement timeouts and SQLite uses a busy timeout, all derived from the
startup migration budget. An unsuccessful migration rolls back schema
and history changes. The previous compatible server can reopen the
ledger without reversing a successful expansion.

Verify that replacement with assignments and deliveries in flight
preserves them without loss or duplication. Workers reconcile on
reconnect within the supported version range established by the
[protocol handshake](0003-protocol-transport-and-auth.md).

### Ledger and retention

Formation event storage and replay are implemented on SQLite and
PostgreSQL. CI exercises both backends, including a disposable PostgreSQL 19
service. SQLite starts ledger writes with `BEGIN IMMEDIATE`. PostgreSQL
uses `READ COMMITTED` and takes a transaction-scoped advisory lock for the
ledger before reading state for a write. PostgreSQL ledger read transactions
use `REPEATABLE READ READ ONLY` and do not take the writer lock. Both
backends use renewable reader leases to gate event kind and version activation.

PostgreSQL also supports connections and migrations over a direct
Supabase connection. The [second-machine Worker acceptance check with
PostgreSQL 19](../release/v0-0-2.md#second-machine-acceptance-status)
passed in the first placement required for v0.0.2.

All Ledger backends follow the [Event envelope, Projection, and retention
contract in ADR 0004](0004-delivery-and-state.md#phase-1-ledger-data).
The original identifier design chose UUIDv7. The v0.0.2 command contract
uses opaque client-chosen Command IDs, including CLI-generated IDs with
an operation prefix. See the [glossary](../../CONTEXT.md#clients-and-workers)
for the retry contract.

Use maintained libraries for general-purpose capabilities. Azami defines
the event envelope, projections, and database-row leases because they
are part of its storage contract. New dependencies must pass
`cargo-deny` checks for MIT-compatible licensing and open advisories.

### Distribution and performance

Distribute azami through Homebrew, direct installation from GitHub
Releases, and mise's `github:` backend. Direct installation supports
archives with SHA-256 checksum verification. Name release
assets with standard target triples. The first targets are x86-64 Linux
and Arm64 macOS. Keep the source-built Homebrew formula until the
release archives are public.

Ship generic binaries and detect CPU features once at startup. Build
releases with link-time optimization (LTO) and one code generation unit.
Keep azami's unsafe code in a dedicated crate.

Measure a representative workload before choosing an optimization.
Adopt SIMD, `target-cpu=native`, or allocator changes only when
measurements justify them. Support performance claims with measured
before-and-after results on the same workload under comparable
conditions. Record the compared versions, platform, workload, and
observed results in `docs/experiments`.

### Library baseline

Prefer maintained libraries for general-purpose work so azami's code
stays small and focused. azami defines its event envelope, projections,
database-row leases, and plugin wire contract. Every new dependency must
pass `cargo-deny` checks for MIT-compatible licensing and unresolved
security advisories.

The `clap` command definitions are the CLI specification. Derive help and
shell completion from those definitions. Evaluate spec-first tooling
such as `jdx/usage` during CLI implementation.

#### Baseline in use

| Component | Purpose |
| --- | --- |
| `tracing` | Instrument operations with structured spans and events. |
| `tracing-subscriber` | Format application logs as JSON. |
| `secrecy` | Wrap tokens in secret types that redact their values in diagnostics. |
| `zeroize` | Clear secret buffers when they are no longer needed. |
| `sha2` | Hash bearer tokens with SHA-256 before storing them on the server. |
| `subtle` | Compare bearer token hashes in constant time. |
| `rustls` | Provide TLS for remote connections. |
| `axum-server` | Serve the axum application over TLS. |
| `prometheus-client` | Serve metrics at `/metrics` with typed label sets that exclude identifiers. |
| `proptest` | Generate lifecycle histories to verify deterministic ledger replay in tests. |
| `toml` | Parse TOML configuration. |
| `serde_spanned` | Keep source spans for configuration validation errors. |
| `thiserror` | Define typed errors that map to stable error codes. |
| `keyring` 3 | Use the operating system credential store where available. |
| `cargo-deny` | Check dependency licenses and security advisories. |
| `cargo-dist` | Build release archives and checksums. See the [release guide](../release.md). |

The Worker interacts with Herdr through its public OpenRPC API and JSON
Schema. Read the agent status reported with OSC 7501 through that API.
Use those structured reports for status observation in place of screen
scraping. [Herdr's API and program status documentation](https://herdr.dev/core/)

#### Next additions

| Component | Purpose |
| --- | --- |
| `clap_complete` | Generate static shell completion from the CLI definitions. |
| `sysinfo` | Proposed collection of fuller Node resource measurements. |
| `turmoil` | Proposed deterministic restart and network-partition simulation. |
| `atomic-write-file` | Proposed helper for writing private credential files atomically. |
| `rmcp` | Implement the MCP surface in `apps/mcp`. |
| `cargo-semver-checks` | Check compatibility of the public `azami-plugin` crate across releases. |

#### Excluded approaches

- **Event-sourcing frameworks** impose conventions on event envelopes,
  replay, and projections. Keep those contracts under azami's control.
- **Dynamic-library plugin loading** couples extensions to a native
  binary interface and runs third-party code in azami's address space.
  Use the versioned wire contract for third-party extensions as defined
  in [ADR 0006](0006-plugins.md).

## Alternatives

- **Require PostgreSQL for every deployment.** This reduces the number
  of adapters to maintain. SQLite supports deployments that need an
  embedded database, while the adapter boundary keeps backend choices
  out of the rest of the application.
- **Use a dedicated Supabase adapter.** An adapter built on the Supabase
  API would add a provider-specific access path. A direct PostgreSQL
  connection reuses the same queries, transactions, and migrations
  as other PostgreSQL deployments.
- **Keep a database on each worker.** Local writes can avoid a network
  round trip. A database per deployment gives events one global order
  and gives reconnecting workers a common record to reconcile against.
- **Use an event-sourcing framework.** A framework supplies conventions
  for replay and projections. Keeping this logic in azami preserves
  control over the shared envelope and the projections rebuilt from it.
- **Retain event facts and message bodies together.** A single table
  simplifies initial reads. Separate storage lets bodies expire while
  preserving the event history needed for replay.
- **Ship binaries tuned for individual CPU variants.** This can improve
  some workloads and increases the number of release artifacts. Generic
  builds serve the supported platforms with runtime feature detection.

## Open questions

- What database schema compatibility window should releases support,
  and how will azami coordinate migrations during rolling replacement?
- What expiration periods apply to each content class, and which limits
  bound recall results?
- Which workloads, datasets, and metrics should form the initial
  benchmark suite for storage, startup, and command latency?
