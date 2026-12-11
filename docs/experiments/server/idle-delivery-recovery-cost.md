# Idle Delivery recovery cost

## Preregistered protocol

Registered on 2026-12-12 before collecting samples. Compare
`099f1489a30fb1bdb0d52b5dfaa962bcfccd6a51` (A) and
`5e929567fedc28b08249ecc53005b4f51c9c7848` (B). Measure the Server cost of
leaving one or ten enrolled Worker Delivery subscriptions open with no
unadmitted work. The candidate scans for late commits and reservations up
to once per second per subscription.

| Item | Protocol |
| --- | --- |
| Entry point | Exercise the production Delivery subscription stream through the test fixture in `apps/server/src/workers.rs`. Use a fresh ledger per process. Enroll distinct Workers, publish a verified observation snapshot, and poll all streams concurrently. Use the same deterministic identities and empty Delivery history in A and B. Stop if a stream exits or yields a Delivery in the idle window. |
| Platforms and resources | Use locked release builds and the same toolchain and local resources within each pair. Run SQLite in a disposable file and PostgreSQL 19 in a disposable cluster over a private local socket. Record the OS, CPU, build and fixture digests, database versions, load, and CPU accounting resolution. Run on dev only with the timed CPUs idle and one-minute load below the logical CPU count. Run one independent SQLite A/B pair on mini and report it separately. |
| Boundaries | Exclude setup and warm-up. Wait for the first recovery scan after opening the streams, then observe six seconds with no new requests. Capture process user plus system CPU, excluding the PostgreSQL process, and report CPU milliseconds per wall second. In separate samples, count completed SQLx statements during the same window by event target, so tracing does not inflate the CPU estimate. Report which transaction or driver operations are outside this statement count. |
| Sampling | For every dev backend and subscription count, collect three A/A pairs and four A/B pairs, alternating A/B and B/A order. Collect CPU and statement-count samples separately. Run one process at a time. Preserve every failed sample and summarize the median paired delta, all pair differences, and A/A spread. |
| Interpretation | Report both absolute and per-subscription cost. Investigate additional CPU time of at least 1 ms per second at ten subscriptions if it exceeds the largest A/A pair difference. Also investigate more than three extra completed recovery statements per subscription per second or any growth beyond the subscription count. The fixture establishes the cost of idle polling with an empty ledger, and the measured width bounds the local comparison. |

Before timing, save the exact command, probe hash, build hashes, CPU
assignment, and host observations in the run manifest. If other workload
interferes, postpone collection. Keep the failure output if equivalent
Worker enrollment, stream lifetime, or SQL observation cannot be proved.
