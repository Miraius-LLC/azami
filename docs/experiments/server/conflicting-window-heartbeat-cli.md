+++
[[trials]]
date = "2026-12-30"
topic = "server"
trial_kind = "latency"
title = "Measure CLI contention during conflicting window Heartbeats"
status = "On hold"
reason = "The three-window writer hold p95 fell from 340–364 ms to 39–80 ms. The share of deployment tail latency remains unmeasured."
revisit_when = "Repeat the 0-, 1-, and 3-window comparison at the deployment's Heartbeat cadence and traffic, and examine writer hold and CLI p95 against the zero-window control."
anchor = "decision"
+++

# Conflicting conversations and Heartbeat writer contention

## Preregistration

Measure repeated Heartbeats when zero, one, or three windows still have a
Member seat but report a different conversation without continuity evidence.
Measure the Ledger writer hold per Heartbeat and the CLI latency on another
Node. The prototype reuses transaction-local access to the shared Team history
in the rejected-rebind branch. Current placement, protected observation,
notice registration, and the full validation for a successful rebind must
continue to apply. Compare the prototype if the three-window workload holds
the writer for over 50 ms per Heartbeat.

The path starts at `apps/server/src/workers.rs:1021`, selects mismatched
seats in `apps/server/src/workers/direct_delivery.rs:335`, and reads their
Event streams within the writer at `packages/storage/src/ledger/rebind.rs:298`.
Time the writer from acquisition through the database completion response.

## Conditions

The base is `33264869bbc9d3b27a12adc134d407c785fb0376`. The prototype
is an archived patch on that base. Both arms use the same observation and
writer instrumentation. The harness runs the debug CLI, an isolated Server,
the existing terminal substitute and a disposable PostgreSQL 19 database
in a local VM. It seeds 29 Teams with 58 Member seats across four Nodes and
63,550 synthetic Events before seating and trial writes. The conflicting
Node reports 50 windows. Two of the three conflicting seats are on the same
Team with 16,000 seeded Events; the third Team has 650 seeded Events. The CLI
operates from a different Node with 30,000 seeded Events on its Team.

Use the real CLI for `member show --team <team>`, `team list`, and
`message write member reviewer --team <team>`. Issue an authenticated
WorkerHeartbeat RPC with a 0, 15, or 35 ms start offset relative to each CLI
process. These paired trials exercise overlap on demand. They do not model
the natural frequency of overlapping Heartbeats and CLI requests. Two other
Nodes run ordinary periodic Heartbeats during the measurement.

The PostgreSQL byte relay uses a nominal delay of either 0 or 600
microseconds per response read. Calibrate with 20 short queries per delay
setting. Large results may span multiple reads. Use the cohort order
0/1/3/3/1/0 within each setting. Each block warms all three commands once and
then measures 15 of each. Each CLI cell has 30 measured pairs. Do not
include warm-ups in percentiles. Log exit codes, Heartbeat outcomes, and
writer transactions separately.

The host is an Apple M1 Max with ten logical CPUs, 64 GiB of memory, and
macOS 27.3. The toolchain is Rust 1.101.0. The shared heavy-check runner
serialized the benchmark with other heavy checks. Unrelated host activity
was not controlled. Host load near the baseline start was approximately 10
over one minute. The experiment measures elapsed time on this development
host and the thresholds should be calibrated separately for deployments.

Both arms used the same PostgreSQL 19.0 image digest
`sha256:a3b48114862b375a73475637947e96ac529f8833eb805f85e9b3c7257e5f03e8`.
The VM provided 2 vCPUs and 2 GiB of RAM. The one-minute host load before
the candidate start was approximately 31 and fell to 17 during the first
part of candidate measurement. The two zero-window controls and the
separate blocks help show the between-arm and within-arm variation.

## Results

### Baseline

All 540 measured CLI calls exited 0 and all 540 paired Heartbeats succeeded.
The test exited 0 and verified that the conflicting Teams' Event streams
did not change. Every Heartbeat made exactly 0, 1, or 3 committed rebind
transactions as intended. The one-window cohort fetched 16,003 Events each
time. The three-window cohort fetched 32,659, including the same 16,003
Events twice. The unaffected cohort read no history in the Heartbeat.

| Added relay delay | Windows | Writer holds per Heartbeat p50/p95 (ms) | Heartbeat RPC p50/p95 (ms) |
| ---: | ---: | ---: | ---: |
| 0 µs | 0 | 0.0 / 0.0 | 6.161 / 8.666 |
| 0 µs | 1 | 121.471 / 139.56 | 139.858 / 176.544 |
| 0 µs | 3 | 259.181 / 339.782 | 302.653 / 436.988 |
| 600 µs | 0 | 0.0 / 0.0 | 13.644 / 27.611 |
| 600 µs | 1 | 129.336 / 173.183 | 166.779 / 244.619 |
| 600 µs | 3 | 279.847 / 364.1 | 371.615 / 485.84 |

Values sum the separate rebind holds within each Heartbeat. The sum excludes

writer acquisition and time between transactions.

The configured relay delay corresponded to 1.060/1.359 ms versus
3.964/4.023 ms p50/p95 on the short-query calibration. In the no-added-delay
cohort, the p95 increase at three conflicting windows versus zero was
225.843 ms for member show, 224.037 ms for team list, and 247.884 ms for
message write. At the higher delay, the command latency did not increase
monotonically with the number of conflicting windows. Relative phase
timing and within-arm spread matter when comparing the CLI tails.

At no added delay, measured message Prepare writer acquisition p95 was
2.512 ms with zero windows and 9.880 ms with three. Measured read command
phases acquired no writer. Those observations show why the larger CLI
difference cannot be assigned wholly to waiting for the writer lock.

### Shared history prototype

Both measurement arms completed 540 measured CLI calls and 540
Heartbeats, plus 36 warm-up pairs each. All commands exited 0 and all
Heartbeats succeeded. The prototype retained the same number of writer
transactions, and each steady-state suffix query returned zero Events.
The candidate short-query calibration was 0.907/1.378 ms and 3.975/4.018 ms
p50/p95 for the two settings.

Values below are baseline → prototype, in milliseconds, as p50 / p95.
There are 30 command samples and 90 Heartbeat samples per cohort.

| Added relay delay | Windows | member show | team list | message write | Writer hold per Heartbeat |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 0 µs | 0 | 115.368 / 133.397 → 113.668 / 141.176 | 51.352 / 68.4 → 49.746 / 57.243 | 67.892 / 84.779 → 63.586 / 80.066 | 0.0 / 0.0 → 0.0 / 0.0 |
| 0 µs | 1 | 233.546 / 275.323 → 113.647 / 127.483 | 159.52 / 193.773 → 50.989 / 60.174 | 176.949 / 208.576 → 59.685 / 78.272 | 121.471 / 139.56 → 3.873 / 5.604 |
| 0 µs | 3 | 185.377 / 359.24 → 112.024 / 140.868 | 156.914 / 292.437 → 49.135 / 53.767 | 93.208 / 332.663 → 55.938 / 65.427 | 259.181 / 339.782 → 10.778 / 79.651 |
| 600 µs | 0 | 136.714 / 158.9 → 134.574 / 157.622 | 70.709 / 94.391 → 68.197 / 75.386 | 138.858 / 162.886 → 136.336 / 156.86 | 0.0 / 0.0 → 0.0 / 0.0 |
| 600 µs | 1 | 251.217 / 421.394 → 138.57 / 150.845 | 181.704 / 203.303 → 68.377 / 78.764 | 257.134 / 302.453 → 130.574 / 154.887 | 129.336 / 173.183 → 12.011 / 16.944 |
| 600 µs | 3 | 146.714 / 268.575 → 134.185 / 147.429 | 72.87 / 93.963 → 67.417 / 81.616 | 143.051 / 296.489 → 131.876 / 154.86 | 279.847 / 364.1 → 35.931 / 38.681 |

For three windows, the two block p95 values for total writer hold were
332.665–339.782 ms at baseline and 16.270–79.787 ms in the prototype
without added delay. With added delay, they were 309.052–385.289 ms at
baseline and 38.529–38.681 ms in the prototype. The writer result exceeds
the within-arm spread in both settings. The three-window Heartbeat RPC p95
fell from 436.988 to 108.062 ms and from 485.840 to 169.635 ms. The
zero-window CLI controls provided a scale for other variation between
the runs. At the higher delay, the three-window team list improvement is
small relative to the spread between baseline blocks, 82.947–186.532 ms.
The individual commands' distributions also depend on when they overlap
the Heartbeat. Treat the per-cell p95 estimates as descriptive.

The seat checks compare the two conflicting Teams' Event streams before
and after each block. The workload has open Tasks and synthetic Reports
but has no outstanding delivery on the conflicting seats that would
qualify for a failure notice. The benchmark therefore measures the
repeated work when no new notice is due.

The existing verified window rebind tests passed on SQLite and
PostgreSQL 19 (2 tests). The existing pending-window notice tests also
passed on both backends (3 tests). These exercise adjacent rebind and
notice paths.

<a id="decision"></a>

## Decision

The baseline and prototype show how the conflicting-window workload
affects concurrent commands. Retain this as a baseline for deployment
attribution. The [30,000-Event follow-up](conflicting-window-heartbeat.md)
examines the same change with a separate writer acquisition probe and
records the integration decision. The prototype checks the current
Team, seat and placement, retains existing notice registration, and
validates a successful rebind through the existing path. A cache miss or
eviction can still require replay.
The benefit depends on repeated Heartbeats and retained history.

The fixture demonstrates a cross-Node contributor to slow calls.
Estimating its share of a deployment's slowest five percent requires
actual overlap, the number of conflicting seats, and their history size.

## Originals and verification

The fixture uses loopback HTTP and synthetic data. Use the existing Rust
shared-entry compatibility test harness with the archived instrumentation
patch and test selector
`audit_l08_latency -- --ignored --nocapture --test-threads=1`.
Both disposable PostgreSQL runs and both focused prototype test commands
exited 0. Cleanup completed for both disposable databases and VMs.

Contact the project maintainers with the checksum below for access to
restricted original logs and the instrumentation archive.

| Artifact | SHA-256 |
| --- | --- |
| Baseline CLI binary | `63750809417fdb7d7c0af681ab62e12d1c102b4a790ec80683609a8b43fdb830` |
| Prototype CLI binary | `6b0826aa55e725f85cd476c3e27e150bc99a4d52a0b6aa84245b45e7e849a678` |
| Baseline log | `6ad6880377cd8e151dc07566ef22f434d041797249caa14ecdc33a680020ba47` |
| Prototype log | `871fb382c23aadeba518966568388dc17613f81b65d1689ee78ccf93a6715b46` |
| Instrumentation patch | `08b507f34b9d72691782595359b8b127a34921a7b8fa36674fb272bc7bcc67d4` |
| Prototype patch | `75a9589b4bf15a5efdb83ea5a2fb8d64fe2b9770afd9af1459ad4aa62858933e` |

## Revisit conditions

To estimate a deployment's tail, repeat the workload with its Heartbeat
cadence and observed range of concurrent requests. Compare the writer p95 and the
three foreground p95 values against the zero-window control.
