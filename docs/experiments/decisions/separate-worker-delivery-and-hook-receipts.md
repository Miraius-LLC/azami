+++
date = "2026-12-12"
area = "Worker"
title = "Separate Worker Delivery and hook Receipt implementation"
status = "On hold"
experiment = "Inspect the Worker Delivery module and executable startup boundaries at 6f3a6b49."
result = "Native input routing and the Unix hook Receipt listener, local storage, and fixtures share a 3,779-line file. Baseline Receipt recovery after replacement passed on both SQLite and PostgreSQL 19.0."
reason = "Move the Receipt module first and preserve the public module path, connection lifetime, input gate and durable acknowledgement order."
+++

Use [the existing Receipt module](../../../apps/worker/src/delivery.rs)
as the boundary. Verify Receipt recovery, Delivery reoffers, and the
Worker input fence on both databases. Consider separating executable
startup after the module move. Keep the
[Worker transport test split](./separate-worker-transport-tests.md) a
separate proposal so the production and test moves can be reviewed independently.

Before reducing the Receipt API, inventory callers of the listener
entry point and its forwarding and receive helpers. In particular,
preserve the supported entry point used by external-process Receipt
fixtures. Determine whether test-only helpers can move behind the
test boundary without reducing coverage of local acknowledgement and
replay. This API change is still on hold.
