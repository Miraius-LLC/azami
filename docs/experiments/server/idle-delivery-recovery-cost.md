+++
[[trials]]
date = "2026-12-12"
topic = "server"
trial_kind = "cpu"
title = "Initial six-second idle SQLite collection"
status = "Unmeasurable"
reason = "An observation without a matched output marker could not enter the comparison."
anchor = "trial-initial-collection"
revisit_when = "Repeat the same fixture with the corrected parser and retain the failure. The retry is recorded separately."

[[trials]]
date = "2026-12-12"
topic = "server"
trial_kind = "cpu"
title = "Six-second idle SQLite subscription cross-check"
status = "On hold"
reason = "The SQLite cross-check shows the additional statements with empty ledgers, but cannot resolve a CPU delta."
anchor = "trial-sqlite-cross-check"
revisit_when = "Repeat the six-second empty-ledger comparison on Linux with one or ten live subscriptions, idle timed CPUs, and one-minute load below the logical CPU count. Investigate an increase of at least 1 CPU ms/s at ten subscriptions if it exceeds the largest A/A pair difference. Also investigate more than three extra recovery statements per subscription per second or growth beyond the subscription count."

[[trials]]
date = "2026-12-12"
topic = "server"
trial_kind = "cpu"
title = "Primary Linux idle Delivery recovery cost cohorts"
status = "On hold"
reason = "Deferred before timing because the required load conditions were unavailable."
anchor = "trial-linux-idle-cost"
revisit_when = "Use one or ten live subscriptions, empty disposable ledgers, and a six-second idle window with the registered low-load gate. Investigate at least +1 CPU ms/s at ten subscriptions above the A/A spread, over +3 statements per subscription per second, or growth beyond the subscription count."
+++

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
32 logical CPUs. Any follow-up should use the registered load limit,
thresholds, and fixture, and report Linux results separately from this
Apple silicon cross-check.

### Trial records

The 2026-12-12 SQLite observation and the deferred primary collection
have separate outcomes. No candidate was selected by the cross-check.

| Method and outcome | Target | Baseline and candidate | Machine conditions | Result and sampling | Reason | Machine dependence | Original evidence (SHA-256) | Revisit conditions |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| <a id="trial-initial-collection"></a> Initial six-second idle SQLite collection; **Unmeasurable**. | `apps/server/src/workers.rs:602` at B; recorded fixture selector above. | Collection used the A/B plan at `099f1489` and `5e929567`. The first attempt produced no accepted sample. | Same macOS cross-check host. Separate per-attempt machine conditions were not recorded. | No completed A/A or A/B pairs. The collector did not recognize the labeled output marker. | An observation without a matched output marker could not enter the comparison. | Undetermined. The failure concerned the collector, not a measured host effect. | Trial log `e03def30ea0f32a11b17c439cde08cc40fe2c381773fc734568afe1138897643`. | Repeat the same fixture with the corrected parser and retain the failure. The retry is recorded separately. |
| <a id="trial-sqlite-cross-check"></a> Six-second idle SQLite subscription cross-check; **On hold**. | `apps/server/src/workers.rs:602` at B; selector above. | A `099f1489`; B `5e929567`. The build digests above are for the release test binaries. | Apple M5 Pro, macOS 27.2.1, 18 logical CPUs, one-minute loads 6.17–11.10, no build started by the fixture. VM status, CPU affinity, and other co-resident processes were not recorded. | One A/B pair per metric and Worker count; A/A: Not measured. One/ten subscriptions: 0→6/0→60 logged SQLx statements in 6 s. Process CPU was zero ticks in each arm, below the 1.67 ms/s resolution. | The SQLite cross-check shows the additional statements with empty ledgers, but cannot resolve a CPU delta. | Undetermined. OS CPU accounting and competing load affect detectability. | Journal `bbbdd3695ffdbc8cec0b592a4cd0d10e333e7df40ca5536b45316c20e0dc3c79`; manifest `bed423e418d17c71cea3e02ce117c2ee3a17a0b2098d755ca94a86dd4de66d88`. | Repeat the six-second empty-ledger comparison on Linux with one or ten live subscriptions, idle timed CPUs, and one-minute load below the logical CPU count. Investigate an increase of at least 1 CPU ms/s at ten subscriptions if it exceeds the largest A/A pair difference. Also investigate more than three extra recovery statements per subscription per second or growth beyond the subscription count. |
| <a id="trial-linux-idle-cost"></a> Primary Linux SQLite and PostgreSQL 19 cohorts; **On hold**. | `apps/server/src/workers.rs:602` at B; same empty-ledger subscription fixture. | Planned A `099f1489`; B `5e929567`. | Shared x86-64 Linux, 32 logical CPUs; host load exceeded the preregistered limit. VM status and other workloads were not recorded. | A/A and A/B: Not measured. Three A/A and four A/B pairs per backend and count were planned, separately for CPU ms/s and statements per second. | Deferred before timing because the required load conditions were unavailable. | Undetermined. | No primary measurement journal was produced. | Use one or ten live subscriptions, empty disposable ledgers, and a six-second idle window with the registered low-load gate. Investigate at least +1 CPU ms/s at ten subscriptions above the A/A spread, over +3 statements per subscription per second, or growth beyond the subscription count. |

## Reproducing the cross-check

The preregistered protocol above describes the subscription fixture and
sampling boundaries. The exact probe patches, runner, sample journals,
failed trial output, and checksums are retained in a restricted archive.
The selector and build instructions below describe the historical run.
A public checkout alone cannot reproduce the instrumented counts.
[Request access](../README.md#raw-records-and-cleanup) using this record
and the sample journal SHA-256 above to identify the archive.

1. Use matching probe code with the listed A and B revisions. The
   subscription and Report runs used the initial probes. The writer run
   used the corrected probes and its separate storage baseline.
2. Build the subscription and Report probes with
   `cargo test --release --locked --offline -p azami-server -p azami -p azami-storage --lib --test cli_smoke --no-run --message-format=json`.
   Build the writer baseline with `-p azami-storage --lib` and the same
   release options. Keep separate target directories and retain each
   build's artifact manifest and log.
3. Run the three experiments separately on arm64 macOS. Use the
   registered idle window, writer hold interval, and lost-reply Report
   boundary. Record process output, per-trial outcomes, and executable
   hashes. Calculate paired differences from the original samples.
