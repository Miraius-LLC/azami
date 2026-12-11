+++
date = "2026-12-12"
area = "Storage"
title = "Share the gated ledger event versions"
status = "Adopted"
experiment = "Derive the writer's gate check and the reader's advertised capabilities from the same event and schema-version pairs."
result = "Commit 8feff2f9 uses a shared iterator. All 76 storage tests passed across SQLite and a disposable PostgreSQL 19.0 server, including legacy Report replay tests. Runtime impact was not measured."
reason = "A new event codec needs one gate declaration. The shared iterator preserves every advertised pair and the existing version 1 and version 2 payloads."
+++

The event encoder and decoder continue to own the stored payload format.
The event registry owns the version pairs that require reader agreement
before writes are activated. [Event registry](../../../packages/storage/src/ledger/event_registry.rs)
