+++
[[trials]]
date = "2026-12-18"
topic = "check"
trial_kind = "latency"
title = "Compare SSD and APFS RAM-backed SQLite test Ledgers"
status = "Declined"
reason = "RAM shortened the four tests by 4.1% in paired median and increased median end-to-end time from 0.485 s to 2.211 s."
revisit_when = "Repeat the same test pass if sync becomes a materially larger share or a shared RAM volume can amortize its setup cost within the measured check."
anchor = "results"

[[trials]]
date = "2026-12-18"
topic = "check"
trial_kind = "diagnosis"
title = "Count SQLite sync work on SSD under production load"
status = "Declined"
reason = "Both SSD passes counted 1,380 fsync calls and zero full or data-only syncs, with aggregate sync shares below 8%."
revisit_when = "Reopen if the same SSD pass shows expensive syncs or an aggregate sync share of at least 10%."
anchor = "ssd-sync-count-follow-up"
+++

# SQLite test Ledgers on SSD and APFS RAM

## Preregistration

Test whether placing disposable SQLite Ledgers on an APFS RAM volume
shortens existing storage checks enough to justify optional local use.
The [previous sync audit](sqlite-test-sync-audit.md) found no SQLite
full sync calls in its sampled paths and ordinary sync accounted for
about 3–7% of runtime in two slow smokes. That result suggests little
benefit for these fixtures. The cases below include a larger Message
contract and delivery admission workload to check that hypothesis.

| Field | Plan |
| --- | --- |
| Source and machine | Use Azami `291b3b54d90c012573a77a36ac4019e463389a01`, the locked debug test binaries, Apple M5 Pro with 18 logical CPUs and 64 GiB RAM, macOS 27.3, Rust 1.100.1, and an external helper with a version 1 protocol for provisioning APFS RAM volumes. Record binary hashes and runtime load. The source and artifacts are identical on both filesystems. |
| Entry point | Prepare once with `cargo test --locked -p azami-storage --lib --test storage --test ledger --no-run --message-format=json`. Run the case names below directly on the three built binaries in the listed order using `--exact --test-threads=1`. Exclude compilation, PostgreSQL, in-memory-only tests, and whole-workspace coverage from the comparison. |
| Placement | Use a new directory under the normal SSD temporary root for A and a new directory on the APFS RAM volume for B. Export `TMPDIR` in the test processes only. The existing `tempfile::tempdir()` and file-backed connection paths then place the Ledger, WAL, and journal together. The build target and logs stay on SSD. Request a fresh 256 MiB APFS RAM volume for each B pass. Require the helper to accept protocol version 1 and confirm it provisioned a RAM volume for the test processes. Preserve volume allocation status and helper timing. |
| Sampling | One pass is all four cases, serially. Warm the executables once on SSD, collect four SSD A/A pairs, then warm once on RAM before four paired A/B samples in order AB, BA, AB, BA. Use only one active process family. Wait while another sustained heavy job is present. Check co-located test and build processes before, during and after each pass. An aggregate above 80% of one logical CPU invalidates that pass. Stop a case after 120 seconds. Preserve timeout, fallback, interruption, placement mismatch, and output mismatch with their reasons. A fallback callback is recorded as an unsuccessful B attempt. |
| Measurements | Primary metric is total elapsed time for the four test processes, including each test's setup and teardown. Also report each case, the RAM wrapper's end-to-end time including setup and cleanup, and the A/A paired variation. Normalize output to case names, pass/fail counts and exit status, omitting elapsed time and artifact paths. After timings, trace one separate pass on each filesystem with a user-space sync interposer and a positive control. Count ordinary `fsync` and `fcntl(F_FULLFSYNC)` separately, record cumulative call time and whether the file was under the assigned scratch root. Trace timings do not enter the decision. |
| Decision | Adopt only if at least four matched A/B pairs preserve the expected outcomes and placement, median paired test time improves by at least 10% and exceeds the largest absolute paired A/A difference, and median end-to-end time also improves by at least 10% over paired SSD. Decline for a complete series below these thresholds. If interference, missing observations, or fallback prevents four matched pairs, leave the result on hold and retain the incomplete attempt. |

The four measured cases use disposable, file-backed Ledgers.

1. [`creates_and_migrates_a_file_database`](../../../packages/storage/tests/storage.rs#L39)
2. [`rebuilds_run_and_assignment_from_reopened_sqlite_ledger`](../../../packages/storage/tests/storage.rs#L99)
3. [`input_admission_requires_the_specialized_writer_and_expires_durably`](../../../packages/storage/tests/ledger.rs#L1600)
4. [`ledger::messages::tests::sqlite_message_storage_contract`](../../../packages/storage/src/ledger/messages/tests.rs#L204)

## Conditions

The host was an Apple M5 Pro with 18 logical CPUs and 64 GiB of memory
on macOS 27.3 (26C62). The locked debug build finished before the timed
series, and all four names matched one test each in the expected test
binaries. No code or test changes were needed for placement. The
external RAM disk helper accepted protocol version 1. Initial status
showed no active reservations or fallback blockers and a 24,576 MiB RAM
budget.

The sync probe's initial assembler branch failed to build. After
correcting the local branch target, a disposable file on SSD generated
one successful ordinary sync and one successful full sync, both inside
the assigned scratch directory. This positive control verifies the
counter and does not measure an Azami test.

## Results

The first admission attempt was held while another check ran
CPU-intensive batches on the host. The quiet-run gate subsequently
passed three samples ten seconds apart. Timed and diagnostic passes
ran from 06:32:53 through 06:33:15 UTC, one at a time, with no measured
CPU activity from the monitored competing check and build processes.
No timed pass was stopped, excluded, or redirected to SSD. All 20
passes completed all four tests with their requested storage placement.
There were 16 timed passes, two warm-ups, and two diagnostic passes.

### Wall time

Times are seconds. Positive A/B savings denote shorter test time on RAM.
The end-to-end times charge preparation, callback and cleanup to RAM.

| Pair | Order | First SSD (s) | Second SSD (s) | Absolute A/A difference (s) |
| --- | --- | ---: | ---: | ---: |
| 1 | A/A | 0.457343 | 0.450337 | 0.007005 |
| 2 | A/A | 0.454223 | 0.454676 | 0.000452 |
| 3 | A/A | 0.451882 | 0.450387 | 0.001495 |
| 4 | A/A | 0.450620 | 0.452606 | 0.001987 |

| Pair | Order | SSD tests (s) | RAM tests (s) | Test saving | SSD total (s) | RAM total (s) |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| 1 | A/B | 0.453700 | 0.434315 | 4.27% | 0.485175 | 2.207098 |
| 2 | B/A | 0.451209 | 0.434577 | 3.69% | 0.482367 | 2.217573 |
| 3 | A/B | 0.476408 | 0.435821 | 8.52% | 0.507864 | 2.201645 |
| 4 | B/A | 0.453211 | 0.435639 | 3.88% | 0.484732 | 2.215142 |

| Measurement | SSD median (s) | RAM median (s) |
| --- | ---: | ---: |
| Migration | 0.01869 | 0.01922 |
| Reopened Ledger replay | 0.02237 | 0.02118 |
| Delivery input admission | 0.02940 | 0.02862 |
| Message storage contract | 0.38285 | 0.36520 |
| All four tests | 0.45346 | 0.43511 |
| End-to-end | 0.48495 | 2.21112 |

The largest A/A paired difference was 7.005 ms and the median was
1.741 ms. The median paired A/B saving was 18.478 ms, or 4.07%,
which cleared the A/A spread and fell below the registered 10%
minimum. End-to-end median time grew by 1.726 s. The helper reported
median preparation of 1.547 s and median detach of 0.101 s. These
short test times and the volume setup cost are specific to the
measured host and case set.

### Sync calls

Each row uses one traced pass per medium. The test-process interposer
loaded in all eight case executions. The measured calls targeted the
assigned scratch directories and completed successfully.

| Case | SSD `fsync` calls / cumulative ms | RAM `fsync` calls / cumulative ms | `F_FULLFSYNC` on SSD / RAM |
| --- | ---: | ---: | ---: |
| Migration | 4 / 0.157 | 4 / 0.094 | 0 / 0 |
| Reopened Ledger replay | 48 / 1.334 | 48 / 0.695 | 0 / 0 |
| Delivery input admission | 60 / 1.576 | 60 / 0.993 | 0 / 0 |
| Message storage contract | 1,268 / 33.793 | 1,268 / 24.665 | 0 / 0 |
| Total | 1,380 / 36.861 | 1,380 / 26.447 | 0 / 0 |

The trace counts direct calls in the test executables. Cumulative call
time is descriptive because calls can overlap across threads.

### Originals and cleanup

The [per-pass timings](fixtures/sqlite-test-ramdisk/samples.csv) have
SHA-256
`555b26bcdae6a7b6157924c9471eadaa90229398cac1b3f0241785031709e6ac`.
The restricted archive contains the harness and sync probe source,
the binary hashes, process outcomes, admission samples, wrapper
stage timings, and reservation status. Contact the Azami maintainers
with archive SHA-256
`1134cd1e94c72b38826012602d5206c91512d4710686f89b9d6bf1178fca24e4`.
All temporary test directories were removed. The helper reported
zero held reservations and no blockers after the final trace.

## Decision

**Declined.** Keep the four tested SQLite paths on ordinary SSD
scratch. The RAM disk saved less than 10% of test time and its
preparation cost increased the end-to-end time. Both media exercised
the same assertions and issued the same sync calls.

## Revisit conditions

Repeat the same four-case pass and paired A/A and A/B comparisons if
ordinary sync becomes a materially larger share of test time or the
same local check can share an already-managed RAM volume across enough
work to amortize preparation. Charge storage preparation and teardown
to the timed check and apply the same 10% thresholds.


## SSD sync count follow-up

### Count-first preregistration

Count `fsync`, `fcntl(F_FULLFSYNC)`, and `fdatasync` separately in two
SSD-only passes through the same four exact tests and binaries, using
fresh scratch through `TMPDIR`. Count results and time inside the calls
with an interposer. A disposable-file control must exercise each counted
symbol successfully. Require successful tests, verified probe loading,
and the same call counts across both passes. Keep invalid and stopped
observations. Concurrent production work continues on the host.

The primary measure is the number and kind of sync calls. The secondary
measure is summed direct call time divided by elapsed test-process time.
It is a diagnostic share, since calls can overlap and load can influence
both times. Compare both full passes and show individual cases. No new
A/A or RAM timing comparison is planned because production work prevents
a controlled A/A on this host.

Decline further timing and adoption if both passes show zero full sync and
zero data-only sync calls, and ordinary sync accounts for less than 10%
of the aggregate test-process time in both passes. Even removing all the
observed sync duration would fall below the earlier test-time adoption
threshold under those conditions. If an expensive sync path is present or
either aggregate share reaches 10%, report the counts and stop pending a
quiet window. Leave the diagnosis on hold if the controls fail or the
passes disagree.

The [earlier audit](sqlite-test-sync-audit.md) observed no SQLite full
syncs and estimated ordinary sync shares of about 3–7% in two slow smokes.
A separate comparison of six tests in another codebase
reported 20.90 s on SSD and 26.74 s and 28.92 s in two RAM runs. That
workload provides context for the RAM volume setup cost. The completed Azami A/A and
A/B above belong to the earlier quiet window.

### Count results

Both passes used the previously recorded locked debug binaries, with
their checksums verified again. Both ran on the same Apple M5 Pro
while production work continued. All eight test invocations passed,
loaded the interposer, and removed their temporary fixtures. The
positive control registered exactly one successful call for each of
the three symbols. The test calls below all targeted the SSD scratch
directory and succeeded. No pass was stopped or excluded.

| Case | `fsync` per pass | `F_FULLFSYNC` per pass | `fdatasync` per pass | Sync share in passes 1 / 2 |
| --- | ---: | ---: | ---: | ---: |
| Migration | 4 | 0 | 0 | 0.82% / 0.70% |
| Reopened Ledger replay | 48 | 0 | 0 | 4.46% / 4.31% |
| Delivery input admission | 60 | 0 | 0 | 4.67% / 4.43% |
| Message storage contract | 1,268 | 0 | 0 | 8.70% / 8.78% |
| Four-case pass | 1,380 | 0 | 0 | 7.96% / 7.93% |

The cumulative direct sync times were 44.381 ms and 40.046 ms.
These diagnostic shares include the timing effect of concurrent
load. They quantify the observed cost in the selected test processes
without an SSD/RAM timing comparison. The restricted originals include
probe sources, the positive control and both passes. Contact the
maintainers with archive SHA-256
`edbed82e552be7fbd602ba15e5c29c055e16fcc4848ce97b5542216d6731f707`.

**Decision: Declined.** The count profiles agreed. No full sync or
data-only sync work appeared, and ordinary sync stayed below the
registered 10% share in both passes. Keep the SSD placement. There
was no new A/A or RAM timing run because the host was in production
use.
