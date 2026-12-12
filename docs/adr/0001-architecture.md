# 0001 — Architecture

## Decision

This records the initial architecture. For the v0.0.2 implementation and
the surfaces still planned, see [ADR 0002](0002-layout-and-boundaries.md)
and the [release roadmap](../roadmap/v0-0-2.md).

- Rust everywhere: tokio for async, Topcoat for the server-rendered web UI.
- One central server per deployment, shared by every terminal (CLI, MCP, web, plugins). Trial servers run in Docker.
- One database per deployment. PostgreSQL is the reference backend. The original
  decision included separate SQLite and Supabase adapters.
  [ADR 0005](0005-storage-and-speed.md#storage-boundary) supersedes the Supabase
  adapter with a direct connection through the PostgreSQL adapter.
- Azami defines its own database schema and stored data format. It provides no database schema or data compatibility with other orchestration systems.
- Plugins hook into the core through named actions and filters, in the style of WordPress. Plugins live in `plugins/`.
- [ADR 0002](0002-layout-and-boundaries.md) defines the repository layout and dependency boundaries.
- First applications: `apps/cli`, `apps/mcp`, `apps/web`. First plugin: `plugins/herdr`. Formation is built first.
- License Azami under MIT and maintain the project in English.
