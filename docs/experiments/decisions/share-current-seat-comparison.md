+++
date = "2026-12-10"
area = "Formation"
title = "Share the current seat comparison"
status = "On hold"
experiment = "Consider sharing the pure occupant and binding comparisons used by application authorization and ledger writes."
result = "The v0.0.2 review found duplicated comparisons in application authorization and storage transaction validation. No implementation or performance change."
reason = "Defer until the two callers can share a pure comparison with tests for the distinct authorization and replay outcomes on SQLite and PostgreSQL."
+++

Each caller owns its Role lookup and error ordering. Ledger writes retain
their session check and compare against the current binding inside the
transaction. A caller that only has a Member and Role can share the
occupant check alone.

The v0.0.2 review compared
[`RunPrincipal::authorize`](../../../packages/application/src/authorization.rs)
and [`require_member_binding`](../../../packages/storage/src/ledger.rs)
at `6f3a6b49`. Keep both enforcement points. A shared predicate should
leave transaction admission, session validation, and rejection ordering
with the current callers.
