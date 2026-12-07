# Changelog

> See the Git history for older details.

## 2026-12

- **Reduce development build work (2026-12-07/⏳)**: Set `debug = 1` for the development profile. Keep the existing Rust cache policy in CI after comparing it with a shared key.

- **Update serde_json for security fixes (2026-12-07/⏳)**: Use serde_json 1.0.157 in builds from the locked dependencies.

- **Define the public plugin hook contract (2026-12-07/⏳)**: Register server-start callbacks using the `azami-plugin` crate.

- **Expose server metrics on loopback (2026-12-07/⏳)**: Scrape readiness and ledger reachability counters from the local health listener.

- **Reject credentials before writing ledger events (2026-12-07/⏳)**: Reject events containing recognized credentials and omit the submitted text from the error.

- **Reduce SQLite ledger replay overhead (2026-12-07/⏳)**: Decode selected columns by position to reduce the work of reading events before replay.

- **Publish release archives and checksums (2026-12-07/⏳)**: Download the azami executable for x86-64 Linux or Apple silicon macOS and verify its SHA-256 checksum.

- **Validate ledger migrations before startup (2026-12-07/⏳)**: Inspect ledger metadata before writing, apply eligible migrations, and report when a migration needs explicit execution.

- **Freeze the v1 ledger payload (2026-12-07/⏳)**: Store a versioned event payload so the SQLite ledger can read existing lifecycle events as the domain types evolve.

- **Make SQLite command retries idempotent (2026-12-07/⏳)**: Return the original result for a matching command ID and report a conflict when the ID is reused for different work.

- **Check server readiness against the ledger (2026-12-07/⏳)**: Report ready after database initialization and verify ledger reachability on subsequent probes.

- **Keep the API port consistent in Compose (2026-12-07/⏳)**: Use the configured API port inside and outside the container.

- **Report stable CLI failures (2026-12-07/⏳)**: Return distinguishable failure codes and exit statuses for server startup, readiness, and migration.

- **Persist and replay Formation lifecycle events (2026-12-07/⏳)**: Store Run, Member, and Assignment lifecycle events in SQLite and rebuild state in ledger order.

- **Model Assignment handover (2026-12-07/⏳)**: Transfer an open Assignment explicitly and preserve its history as a seat changes hands.

- **Parse versioned Formation files (2026-12-07/⏳)**: Define roles, a coordinator, and assignment defaults in TOML with source diagnostics for invalid input.

- **Add the central server container (2026-12-07/⏳)**: Run the server in the reference Docker Compose deployment with PostgreSQL.

- **Assemble one azami executable (2026-12-06/⏳)**: Use one command line for server startup, migration, and help.

- **Connect to SQLite and PostgreSQL (2026-12-06/⏳)**: Use one configured database per deployment, including a direct PostgreSQL connection for Supabase.
