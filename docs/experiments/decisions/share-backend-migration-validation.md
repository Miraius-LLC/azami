+++
date = "2026-12-12"
area = "Storage"
title = "Share backend migration validation orchestration"
status = "On hold"
experiment = "Compare the SQLite and PostgreSQL adapter validation and migration steps at 6f3a6b49."
result = "Both adapters already share the compatibility plan and apply helpers. The baseline rejected a ledger missing its applied Event table on both databases."
reason = "Preserve each adapter's timeout, lock scope, rollback and pooled-connection cleanup. Revisit if a shared orchestration step can reduce duplication while retaining those guarantees."
+++

[SQLite](../../../packages/storage/src/sqlite.rs) restores the connection's
busy timeout after the migration. [PostgreSQL](../../../packages/storage/src/postgres.rs)
uses session and transaction locks and closes a connection holding session
state. Retain both database-specific catalog queries and lock behavior.
Verify incomplete restores, startup deadlines, older ledgers, and lock
cleanup before adopting a refactor.
