+++
[[trials]]
date = "2026-12-16"
topic = "storage"
trial_kind = "latency"
title = "Remove the writer fence from Message reads"
status = "Adopted"
reason = "All 48 contended reads finished before writer completion, up from zero. Access and body retention checks still pass."
anchor = "results"

[[trials]]
date = "2026-12-16"
topic = "storage"
trial_kind = "diagnosis"
title = "Restore each Team once per Message notice scan"
status = "Adopted"
reason = "Three notices across two Teams need two history reads instead of three. Notice order and attempts matched."
anchor = "results"

[[trials]]
date = "2026-12-16"
topic = "storage"
trial_kind = "latency"
title = "Run the initial Message snapshot probe"
status = "Stopped"
reason = "The probe expected an initial notice attempt of zero and failed during warm-up."
anchor = "initial-probe"
revisit_when = "Use the documented initial attempt of one and the same body, order, and pagination assertions."
+++

# Message read snapshots and notice scan restoration

## Preregistration

Compare baseline `ec282484` to the two successive candidates using the
same storage entry points and synthetic fixture on a shared macOS arm64
host. Use the workspace development test profile and pinned Rust toolchain.
Run the same probe twice against the baseline for A/A and twice against
the final candidate, in A1, B1, B2, A2 execution order. Record CPU count,
memory, toolchain, load at each arm, elapsed times, executable and
fixture hashes, and failed or interrupted attempts. Retain the raw data.

Use a fresh local file-backed SQLite database per arm, the default
journal, one enrolled synthetic Node, two Teams, and three pending
Messages on the same Node. Fix the notice deadline so Delivery ID
determines ties. Test exact Message read, inbox read with a one-item
limit, and a notice scan. For each operation discard two warm-ups and
keep twelve samples per arm. Time storage calls only, excluding setup
and writer completion. Alternate idle and concurrent-writer reads.
For the latter, a separate transaction updates a non-body Message field
after acquiring the writer fence and holds it for a scheduled 50 ms.
Record actual writer completion separately. A second connection performs
the read while the writer is open.

Require the same bodies, page shape, ordered notice IDs and attempts,
and results of the existing access tests. Require reads to complete
while the writer fence is held and notice history reads to drop from
three to two per scan. Compare each arm's median and range in
milliseconds. Treat the idle and notice timing changes as inconclusive
if they do not exceed A/A variation. Stop timing if a call fails or
the checked outputs differ, retaining the failed attempt. The test
does not estimate deployment percentiles or network latency.

## Conditions

The shared host ran Darwin 27.3.0 on arm64 with 18 logical CPUs and
64 GiB RAM. The probe used Rust 1.100.1, Cargo's development test
profile, default SQLx pool settings, and one test process at a time.
There was no CPU pinning, file-cache flush, or isolated background
workload. The recorded one-minute load ranged from 27.14 to 31.84.
Each arm initialized its own database and warmed the entry points.

Baseline was `ec282484fd8dc862cffc6d947828855deb715c77`. Candidate was
`f8cb8cdd9474f3f097a3f0cfbd52c45c86977eb8`, which includes the Message
read commit `c1b3c46f3d97a11c626c126328ec4b536dd54828`. Entry points
were [Message read and inbox](../../../packages/storage/src/ledger/messages.rs#L878)
and [notice candidate scan](../../../packages/storage/src/ledger/message_notices.rs#L347).
The writer updated the acceptance timestamp, leaving body, expiration
and order intact. Notice IDs were generated and sorted for comparison
within each arm. Neither generated IDs nor Message bodies are logged.

### Reproduce

Start with a disposable `git archive ec282484` checkout. Copy
[probe.rs](fixtures/message-read-snapshot/probe.rs) next to
`packages/storage/src/ledger/messages/tests.rs` as `snapshot_probe.rs`,
and append `mod snapshot_probe;` with path `snapshot_probe.rs` to
`tests.rs`, using the path attribute below. Build using the checkout's
pinned tools.

```sh
printf '\n#[path = "snapshot_probe.rs"]\nmod snapshot_probe;\n' \
    >> packages/storage/src/ledger/messages/tests.rs
mise exec -- cargo test --locked -p azami-storage --lib --no-run --message-format=json
```

From Cargo's JSON, copy the executable for `azami_storage` as the
baseline probe before rebuilding. Run the exact test below. Then apply
`git diff ec282484 f8cb8cdd -- packages/storage/src/ledger/` from the
repository to the archive, rebuild and copy the candidate executable.
Run the candidate twice and the saved baseline once more with the same
arguments. Sample one-minute load before and after each invocation.

```sh
"$probe" --exact ledger::messages::tests::snapshot_probe::measure_read_and_notice_snapshot \
    --nocapture --test-threads=1
```

### Initial probe

The [first invocation](fixtures/message-read-snapshot/stopped-probe.txt)
stopped during warm-up because it expected a zero-based initial notice
attempt. The domain returns one for the first attempt. The corrected
assertion was used for every measured arm. The stopped arm contributed
zero timed samples.

## Results

All four arms passed their body, cursor presence, notice ID order and
notice attempt checks and collected all 60 planned samples per arm.
Raw output is available for [A1](fixtures/message-read-snapshot/A1.txt),
[B1](fixtures/message-read-snapshot/B1.txt),
[B2](fixtures/message-read-snapshot/B2.txt) and
[A2](fixtures/message-read-snapshot/A2.txt). Each output includes the
binary hash and observed host load. The [SHA-256 manifest](fixtures/message-read-snapshot/SHA256SUMS)
covers the raw files, stopped arm and corrected probe.

Each latency cell has twelve samples per arm. Times are milliseconds.
The last column uses nearest-rank percentiles over 24 samples per
variant. At this size p99 is the maximum and the tails are descriptive.

| Operation | A1 / A2 median | B1 / B2 median | Median baseline → candidate | p95 / p99 baseline → candidate |
| --- | ---: | ---: | ---: | ---: |
| Exact read, idle | 0.370 / 13.857 | 7.789 / 9.828 | 7.705 → 9.828 | 22.314 / 30.713 → 32.312 / 32.665 |
| Exact read, writer | 78.021 / 89.032 | 2.287 / 10.048 | 84.772 → 6.625 | 106.250 / 114.044 → 25.007 / 30.473 |
| Inbox, idle | 0.442 / 7.540 | 4.284 / 15.345 | 5.064 → 9.480 | 22.533 / 22.671 → 24.428 / 25.816 |
| Inbox, writer | 77.742 / 90.761 | 0.578 / 9.158 | 80.085 → 8.217 | 96.306 / 98.883 → 22.910 / 37.711 |
| Notice scan, idle | 0.655 / 10.600 | 5.251 / 11.521 | 8.818 → 9.889 | 21.569 / 27.863 → 17.467 / 19.435 |

Baseline reads finished before writer completion in 0 of 48 samples.
Candidate reads did so in 48 of 48. The candidate writer completed
in 52.295–65.968 ms across those samples. The notice scan restored
three histories per sample on the baseline and two on the candidate.

The idle medians moved within the observed baseline A/A differences
of 13.487 ms for exact read, 7.099 ms for inbox and 9.945 ms for the
notice scan. The arms also varied within each revision. The experiment
does not establish an idle latency change.

The storage suite passed 99 tests with 28 skipped. The separate
PostgreSQL 19 Message contract passed against a disposable cluster.
Both backends exercised reads while the writer fence was held,
rejection after a late live-credential change, existing revoked and
foreign read paths, and an A/B/A notice sequence with two Team
restorations. Existing reservation checks still ran. Formatting,
storage Clippy and the documentation checks passed.

## Decision

Adopt the read snapshot for both Message read forms. The writer wait
was removed in the fixture while the late live-credential veto retained
its effect. Adopt the notice scan reuse based on the directly counted
history reads and matching offers. The number of histories depends on
the candidate distribution in a snapshot. The latency magnitudes are
specific to this workload and host conditions.

## Revisit conditions

Repeat the idle comparison under controlled host load with a larger
mixed-Team fixture before attributing a wall-time change to the notice
scan. Keep candidate order and attempts fixed and compare one replay
per distinct Team and the paired wall-time medians against A/A spread.
