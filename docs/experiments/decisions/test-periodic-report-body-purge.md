+++
date = "2026-12-11"
area = "Testing"
title = "Exercise periodic report-body cleanup through server startup"
status = "On hold"
experiment = "Use a controllable clock and a real ledger to exercise the periodic task in `apps/server/src/lib.rs`, including task shutdown."
result = "Storage contract tests cover expiry, body-only deletion, and replay without restoring the body on SQLite and PostgreSQL. The server scheduling path remains unverified by a dedicated test."
reason = "An end-to-end test of the 60-second interval needs deterministic clock control and a real ledger. Keep the storage contract tests as the release coverage. Revisit when the maintenance task changes or the server harness can advance its clock without adding a production configuration option."
+++
