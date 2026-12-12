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
| Platforms and resources | Use locked release builds and the same toolchain and local resources within each pair. Run SQLite in a disposable file and PostgreSQL 19 in a disposable cluster over a private local socket. Record the OS, CPU, build and fixture digests, database versions, load, and CPU accounting resolution. Run the primary x86-64 Linux measurements only with the timed CPUs idle and one-minute load below the logical CPU count. Run one independent SQLite A/B pair on the arm64 macOS cross-check host and report it separately. |
| Boundaries | Exclude setup and warm-up. Wait for the first recovery scan after opening the streams, then observe six seconds with no new requests. Capture process user plus system CPU, excluding the PostgreSQL process, and report CPU milliseconds per wall second. In separate samples, count completed SQLx statements during the same window by event target, so tracing does not inflate the CPU estimate. Report which transaction or driver operations are outside this statement count. |
| Sampling | For every backend and subscription count on the primary Linux host, collect three A/A pairs and four A/B pairs, alternating A/B and B/A order. Collect CPU and statement-count samples separately. Run one process at a time. Preserve every failed sample and summarize the median paired delta, all pair differences, and A/A spread. |
| Interpretation | Report both absolute and per-subscription cost. Investigate additional CPU time of at least 1 ms per second at ten subscriptions if it exceeds the largest A/A pair difference. Also investigate more than three extra completed recovery statements per subscription per second or any growth beyond the subscription count. The fixture establishes the cost of idle polling with an empty ledger, and the measured width bounds the local comparison. |

Before timing, save the exact command, probe hash, build hashes, CPU
assignment, and host observations in the run manifest. If other workload
interferes, postpone collection. Keep the failure output if equivalent
Worker enrollment, stream lifetime, or SQL observation cannot be proved.

## SQLite cross-check on Apple silicon

On 2026-12-12, the Apple M5 Pro host had 18 logical CPUs and ran macOS
27.2.1, Rust 1.100.1, and the bundled SQLite. One-minute load ranged from
6.17 to 11.10. No experiment-owned build ran during collection. A first
trial failed because the collector missed an output marker preceded by a
test-harness label. The retry corrected the parsing and retained the
original failure output. All eight retry trials exited 0 and every stream
stayed open without a Delivery.

| Subscriptions | Metric | A | B | B − A |
| ---: | --- | ---: | ---: | ---: |
| 1 | Completed SQLx query events in 6 s | 0 | 6 | +6 |
| 10 | Completed SQLx query events in 6 s | 0 | 60 | +60 |
| 1 | Process CPU counter change in 6 s | 0 ticks | 0 ticks | 0 ticks |
| 10 | Process CPU counter change in 6 s | 0 ticks | 0 ticks | 0 ticks |

Each line has one serial A/B pair. The standard macOS process CPU counter
reports hundredths of a second, about 1.67 ms/s per tick in this window.
The CPU comparison is below that resolution. The query-event increment
was about one per Worker per second with an empty ledger. It measures
logged statements, with no claim about SQLite driver transaction calls
or PostgreSQL round trips. Background request load, large ledgers, and
recently changed Run history were outside this fixture.

Release test binaries were
`9f4b29de5ccfb1919cf177ff317acd6c4eddaf966800198ac5f6153bbfa25ca6` (A)
and `f6c18c9f059d922787edf1f4426822ff2de5c91ecc92ca8c9fa21cab0a7650fd` (B).
The test selector was
`workers::tests::measure_idle_delivery_recovery --ignored --nocapture --test-threads=1`.
The captured sample journal SHA-256 is
`bbbdd3695ffdbc8cec0b592a4cd0d10e333e7df40ca5536b45316c20e0dc3c79`.
## Release decision and remaining measurements

The release can proceed with the SQLite cross-check above. One pair
per Worker count completed for the CPU and SQLx measurements. The
registered Linux A/A and repeated A/B cohorts for SQLite and PostgreSQL
19 were deferred before timing because the host load exceeded its
32 logical CPUs. Run them when the host is naturally quiet and append
them here. Keep the Apple silicon results separate from the Linux
cohorts and use the original thresholds and fixture on resumption.

## Reproducing the cross-check

The internal experiment artifact `p6-latency-r2-20261212` contains the
three probe patches, runner, sample journals, and failed trial output.
The Formation report records the artifact location for authorized
readers. Its `SHA256SUMS` covers the originals. Keep these temporary
patches in dedicated checkouts.

1. Check out A and B at the commits listed above and apply the matching
   probe patch from the artifact. The published cross-check used
   `probes/initial` for subscription and Report runs. For the writer
   comparison use the corrected patches in `probes` and the storage-only
   A checkout at its separately preregistered baseline commit.
2. For the subscription and Report probes, build with
   `cargo test --release --locked --offline -p azami-server -p azami -p azami-storage --lib --test cli_smoke --no-run --message-format=json`
   and retain each build's artifact manifest and log. For the writer
   baseline, build with `-p azami-storage --lib` and the same release
   options. Keep distinct targets so the Report fixture can still invoke
   its own revision's executable.
3. On the arm64 macOS cross-check host, invoke the artifact's `run.py` with its build
   manifest folder, a fresh output directory, the experiment name
   (`idle`, `writer`, or `report`), and the archived runner's
   `--mini` option for the macOS cross-check. The runner records
   process outputs, per-trial results, and executable hashes. Run
   `summarize.py` on the result directories to reproduce the paired
   differences.
