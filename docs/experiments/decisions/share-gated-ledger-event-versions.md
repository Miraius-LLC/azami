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

In [the v1 codec](../../../packages/storage/src/ledger/v1.rs), stored
Delivery deferral and non-submission reasons have their own types and
explicit conversions. This keeps a domain rename or representation
change from silently changing the established v1 JSON. The inspection
that motivated this separation did not observe an unreadable legacy
payload. The stored strings and shapes remain the compatibility
contract when changing the domain types.

The oversized Codex handoff change separately verifies that the new
deferral reason is rejected while a reader lacks its codec and can be
written once after that reader retires, on SQLite and PostgreSQL 19.
That coverage applies to recording the deferral and retrying its
command ID. A still-pending Delivery whose write was rejected can wait
for Worker reconnection before it is offered again. Treat any earlier
reoffer on reader retirement as a separate behavior to test. See
[Delivery deferral](../../../openspec/changes/archive/2026-12-27-add-message-delivery/specs/message-delivery/spec.md)
and the [event registry](../../../packages/storage/src/ledger/event_registry.rs).
