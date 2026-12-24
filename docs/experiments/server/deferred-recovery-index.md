+++
[[trials]]
date = "2026-12-20"
topic = "server"
trial_kind = "latency"
title = "Discover deferred Tasks with an evidence index"
status = "On hold"
reason = "The initial candidate scheduled all 16 samples in 10–31 ms. Review found that a fenced reoffer history read could still delay dispatch."
revisit_when = "Repeat the same two- and 15-second reconnect cohorts if schedule latency reaches two seconds on either backend."
anchor = "recovery-schedule-latency"

[[trials]]
date = "2026-12-20"
topic = "server"
trial_kind = "latency"
title = "Repeat recovery schedule timing after dispatch review"
status = "On hold"
reason = "The reviewed candidate scheduled all 16 samples in 10–22 ms. Integration and deployment are pending."
revisit_when = "Repeat both reconnect cohorts if schedule latency reaches two seconds, or if a trial misses an inherited check or fenced reoffer."
anchor = "recovery-dispatch-review"

[[trials]]
date = "2026-12-20"
topic = "server"
trial_kind = "latency"
title = "Verify schedule timing with independent recovery jobs"
status = "On hold"
reason = "The independent recovery candidate scheduled all 16 samples in 10–31 ms. Integration and deployment are pending."
revisit_when = "Repeat both reconnect cohorts if schedule latency reaches two seconds, or if a blocked recovery job delays the other jobs."
anchor = "independent-recovery-jobs"

[[trials]]
date = "2026-12-20"
topic = "server"
trial_kind = "wall"
title = "Measure writer lock during deferred recovery index creation"
status = "On hold"
reason = "The synthetic lock measurements completed on both backends. Deployment timing depends on a rehearsal with a representative copy."
revisit_when = "Run the explicit migration against a copy of the intended Ledger with writers stopped. Require the full operation to fit the maintenance window before scheduling deployment."
anchor = "index-build-while-writes-are-stopped"

[[trials]]
date = "2026-12-20"
topic = "server"
trial_kind = "latency"
title = "Time a recovery subscription without the full native capability set"
status = "Stopped"
reason = "The fixture omitted the Receipt capability. The Server did not open the recovery stream, so the samples cannot compare discovery speed."
revisit_when = "For the same 3,000-entry fixture, advertise the complete native capability set and run the recovery subscription in both revisions with identical reconnect intervals."
anchor = "invalid-attempts"
+++

# Discover deferred Tasks with an evidence index

> Historical fixture source at `0f062f052`: [`docs/experiments/server/fixtures/deferred-recovery-index`](https://github.com/Miraius-LLC/azami/tree/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/server/fixtures/deferred-recovery-index).

The measured evidence-index migration and probe are outside develop.

The timing results depend on backend, history and reconnect conditions. Machine independence is Unverified.

## Preregistration

Compare the design-only baseline `e31a8a4c` with the index and scheduler
candidate `5cb94c38` in matching worktrees. Run serially inside one shared Linux
runner slot. Use disposable SQLite files and a PostgreSQL 19 cluster.
Keep the same compiler profile and workload within each pair.

For each backend, compare two repetitions with 2 and 15 seconds per
generation, 3,000 prior registrations and one Task with definitive
non-submission after admission. Repeat with 3,000 deferrals in ended
Teams. Append the target after the historical entries in both cohorts.
Baseline and candidate use the same probe, which now exercises
the production subscription entry on the current protocol. Report
time from snapshot to a visible retry schedule entry. Censor at 6 s
(three generations) or 30 s (two generations). The clean fixture
candidate must discover within 2 s. Report the resolved-deferral cohort
separately. The scheduler tests cover actual checks and duplicate fences.

Measure write-lock hold duration for the exact index DDL on a seeded
Ledger event table of 65,000 and 260,000 rows. Receive the write lock
first and measure index creation through commit. Run three repetitions
per size on both backends. Synthetic rows use 256-byte transition
bodies and one matching Event per 32 rows. Use the measured range for
planning a rehearsal on a representative copy, since storage, payloads,
and existing writers affect production downtime.

## Conditions

Use [the recovery probe](fixtures/deferred-recovery-index/probe.rs) as an
extra included file in `apps/server/src/workers/tests.rs` in both temporary
checkouts. Run the same test serially on both revisions:

```sh
mise exec -- cargo test --locked -p azami-server --lib \
  workers::tests::measure_direct_recovery_scan -- \
  --exact --ignored --nocapture --test-threads=1
```

Unset `AZAMI_TEST_POSTGRES_SCAN_REPRO` for a fresh SQLite file, or set it
to a new database on a dedicated PostgreSQL Unix socket with
`AZAMI_TEST_POSTGRES_DISPOSABLE=1`. Set `AZAMI_SCAN_RESOLVED_DEFERRALS=1`
for the ended Teams that contain cancelled deferred Tasks. Separate
snapshot acceptance from the earlier connection setup. The timing ends
at the first observation of the published retry schedule. Fixture setup
and cleanup are outside each sample.

Use [the index probe](https://github.com/Miraius-LLC/azami/blob/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/server/fixtures/deferred-recovery-index/measure-index.ts)
from the candidate checkout with a disposable PostgreSQL database
named `recovery_lock` in a private Unix-socket cluster. Set
`AZAMI_TEST_POSTGRES_DISPOSABLE=1` and point `AZAMI_SCAN_TMP` at a
temporary directory. Run the file with Bun. PostgreSQL holds a SHARE
table lock through COMMIT and SQLite holds its write transaction from
`BEGIN IMMEDIATE` through COMMIT. The PostgreSQL clock includes the
local exchange after COMMIT. Both database directories are on temporary
memory-backed storage. The duration covers DDL and commit. Existing
writer contention and remaining startup steps are outside the measurement.

The shared Linux host used an AMD Ryzen 9 9955HX with CPU affinity
0–31, Linux 7.3.6, Rust 1.100.1, and PostgreSQL 19.0. Test binaries were
unoptimized, with debug info and incremental compilation disabled.
One runner slot was used serially. Other users could use the other
slot, and the journal records the load at each cohort. Virtualization
status is unverified. A/A spread is unmeasured.

## Results

<a id="recovery-schedule-latency"></a>

### Recovery schedule latency

The probe subscribes at [the Worker transport entry point](../../../apps/server/src/workers.rs#L216)
and exercises [recovery discovery](../../../apps/server/src/workers/registry/recovery.rs#L212)
over [the evidence query](../../../packages/storage/src/ledger/recovery.rs#L122).

The candidate scheduled the target in all 16 samples on the first
connection, within 10–31 ms of snapshot acceptance. This includes both
reconnect intervals, both databases, and both history shapes. The
reported connection-to-snapshot time was below one millisecond in
each candidate sample at the probe's whole-millisecond resolution.

The baseline reached the observation limit in all 16 samples. Values
prefixed with `>` are lower bounds at censoring. They include the
successive generations and do not estimate the eventual schedule time.
Each cell contains two samples in repetition order, in milliseconds.
Connection-to-snapshot time was below one millisecond in the last
generation of each baseline sample as well.

| Backend | History | Reconnect interval (s) | Baseline (ms) | Candidate (ms) |
| --- | --- | ---: | --- | --- |
| SQLite | Completed registrations | 2 | >6004, >6010 | 11, 11 |
| SQLite | Completed registrations | 15 | >30004, >30005 | 10, 11 |
| SQLite | Resolved deferrals | 2 | >6011, >6006 | 21, 31 |
| SQLite | Resolved deferrals | 15 | >30007, >30005 | 21, 31 |
| PostgreSQL | Completed registrations | 2 | >6011, >6006 | 11, 11 |
| PostgreSQL | Completed registrations | 15 | >30005, >30005 | 11, 10 |
| PostgreSQL | Resolved deferrals | 2 | >6008, >6007 | 21, 21 |
| PostgreSQL | Resolved deferrals | 15 | >30004, >30004 | 20, 21 |

<a id="index-build-while-writes-are-stopped"></a>

### Index build while writes are stopped

The probe uses the DDL from SQLite migration 0022 (historical path `packages/storage/migrations/sqlite/0022_index_deferred_recovery.sql`)
and PostgreSQL migration 0018 (historical path `packages/storage/migrations/postgres/0018_index_deferred_recovery.sql`).

Both query planners used the partial `azami_ledger_events_deferred_recovery`
index on the synthetic ledgers. SQLite used an index search on Node and
sequence. PostgreSQL used an index-only scan with the same bounds.

| Backend | Events | First series, three lock times (ms) | Second series, three lock times (ms) |
| --- | ---: | --- | --- |
| SQLite | 65,000 | 23.566, 24.934, 23.563 | 110.386, 108.699, 98.189 |
| PostgreSQL | 65,000 | 12.629, 16.413, 14.749 | 103.460, 74.577, 60.124 |
| SQLite | 260,000 | 92.567, 88.419, 91.131 | 232.419, 202.276, 118.500 |
| PostgreSQL | 260,000 | 46.833, 32.018, 44.987 | 94.374, 33.972, 51.781 |

The same DDL probe was run twice. The repeat spread is large on this
shared host. In these samples all lock durations were below 0.24 s.
A production maintenance window requires a separate rehearsal with a
representative Ledger and storage.

<a id="invalid-attempts"></a>

### Invalid attempts

The first build failed before measurements because the migration's SQL
value needed an explicit string source for the catalog check. The first
combined run had a Server compile error in short-reference handling, two
PostgreSQL tests with pre-index catalog expectations, and an obsolete
disconnect call in the timing fixture. Its standalone DDL series above
remained valid. The next run fixed those errors but the reconnect test
fixture initially tried to enqueue more ordinary offers than the
channel could hold. The final test fills the actual bounded channel.
The first switch back from the baseline checkout reused a stale storage
build in the shared Cargo target and failed at compile time. A later
probe omitted the Worker Receipt capability, so neither Server entered
the recovery stream. That batch was stopped. The corrected probe takes
its native capability set from the protocol and uses it for both
revisions. Its first build compared the read-only offer action with an
integer. The final build compares it with the protocol enum. Only
corrected probe samples contribute to the recovery comparison.

### Compatibility verification

| Server | Worker | Expected behavior | Evidence |
| --- | --- | --- | --- |
| Baseline | Candidate | The existing protocol and recovery capability stay usable. Discovery still uses the earlier registration scan. | Static comparison of the protocol and Worker sources. Mixed binary run unverified. |
| Candidate | Baseline with recovery capability | The candidate finds the deferred Task and sends the existing read-only recovery check. | The subscription and reconnect tests exercise the existing capability and check actions. Mixed binary run unverified. |
| Candidate | Peer without recovery capability | No Task recovery offer. Ordinary subscription and late Receipts remain available. | The PostgreSQL capability test and both native router late Receipt tests passed. |

### Evidence

The [sample journal](fixtures/deferred-recovery-index/samples.txt)
contains the 32 valid recovery samples, 24 index lock measurements,
query plans, and cohort loads. Its SHA-256 is
`062b4f3a727a6d09286f21e63e8b8f6c8ccd62fa756a907db815d37e5af3021c`.
The product patch SHA-256 is
`1d7bf80ace60ad0b93d29c6454687771fbd76cd5e468ec074d3050d1f824498e`.
The probe SHA-256 is
`39e24a38a55974f26e6decd319d31c684f22b8078babf8e383a4bbd036043a44`.
The index probe SHA-256 is
`92e424d413faa5b9cac93dbeb70ffd0f3819c590b0b1c025eae6cd9ca3c6365b`.

The unfiltered originals contain private machine paths and are
restricted. Contact the maintainers with this record and a checksum
to request access.

| Original | SHA-256 |
| --- | --- |
| Initial build | `af2d4a201478e60b50bf19c547c975c4e16dfb6585e0b07f627c8817a5a83941` |
| First checks and first index run | `9447a7da4c2073d970006c905730ad44197c590dac2406b7d4816a5dc9e92fdd` |
| Final product checks, stopped probe, and second index run | `53cc92864191aa1929289d44ba4db5363c9b71e4b1f054a07e52f04fd0dc0868` |
| Corrected probe build failure | `7b7f3edd8323e2541b6ceac035f4c179c47da7483113245bff07ecee08c32b73` |
| Valid recovery run | `14c1228d2213541180bfe5863f2130feb18ea322ef740b63cb7c8ff373036ded` |

<a id="recovery-dispatch-review"></a>

### Recovery dispatch review

The first candidate published the schedule before reading fenced
reoffer history but could wait for that read before dispatching a
`CheckRecovery`. Ready checks could also keep committed offers from
being reissued. The reviewed candidate gives both paths a turn and
advances the earliest retry when it sends a check. The regressions
pause the history read, leave an inherited check unanswered while
reissuing a fenced offer with its original ID, and reconnect repeatedly
before each unanswered check is due again.

The rerun uses the same recovery probe, history sizes, reconnect
intervals, backends, and serial shared runner. The 16 baseline samples
and 24 index-lock measurements above are reused. The migration and its
index DDL are unchanged. The schedule acceptance threshold remains
two seconds on both backends for both reconnect intervals.

An initial verification attempt stopped on test compilation errors.
The next attempt omitted the unanswered-reconnect test from its
filter and stopped before timing. The final run selects that test
explicitly and starts measurements after all targeted tests,
formatting, Clippy, and OpenSpec validation pass.

The reviewed candidate `7a8910d3` scheduled all 16 samples on the
first connection, within 10–22 ms of snapshot acceptance. All
connection-to-snapshot samples rounded down to zero milliseconds.
Each cell contains both repetitions, in milliseconds.

| Backend | History | Reconnect interval (s) | Reviewed candidate (ms) |
| --- | --- | ---: | --- |
| SQLite | Completed registrations | 2 | 10, 10 |
| SQLite | Completed registrations | 15 | 11, 11 |
| SQLite | Resolved deferrals | 2 | 20, 16 |
| SQLite | Resolved deferrals | 15 | 20, 22 |
| PostgreSQL | Completed registrations | 2 | 11, 11 |
| PostgreSQL | Completed registrations | 15 | 10, 11 |
| PostgreSQL | Resolved deferrals | 2 | 10, 14 |
| PostgreSQL | Resolved deferrals | 15 | 11, 12 |

The [review sample journal](fixtures/deferred-recovery-index/review-samples.txt)
has SHA-256 `60b517b924510f886c73b2cafc007e74d578e55db4d9a9b4cbb202f7465f44d8`.
The measured product diff has SHA-256
`305e5b1e1dfbb04fd062ba9665e4b28b010374f73690eab9bf46b902972c20cb`.

| Restricted original | SHA-256 |
| --- | --- |
| Test compilation failure | `e7ee4c44ba8e0b199ab1a7abe79e5ab6248b9eb6c699343f98c52addf59a1181` |
| Verification stopped before timing | `d290b341d1d33a73b3cb21edcb1be8de191df969c9641490ebf618de5311e552` |
| Final verification and recovery timing | `b5039602f2d94a8bd8d4baae3219b24d72fee7365e7f4fca9c5c0394e24ebdc0` |

<a id="independent-recovery-jobs"></a>

### Independent recovery jobs

Repeat the candidate-only measurement after page discovery, fenced
reoffer preparation, and due check preparation move into independently
polled jobs. Use the same probe and the same two repetitions at 2 and
15 seconds, 3,000 prior completed registrations and resolved deferrals,
and both database backends. Keep the original baseline and the 10–22 ms
reviewed candidate samples for comparison. The acceptance threshold
remains two seconds from observation acceptance to the retry schedule.
Regression tests separately hold each job pending while the other two
progress. The probe measures publication of the schedule.

The independent candidate `14cf6044` scheduled all 16 samples on the
first connection, within 10–31 ms of observation acceptance. The
reviewed candidate measured 10–22 ms. Both met the two-second target.
The host load differed between runs and the sample count is small,
so the spread does not establish a latency change. Connection to
snapshot acceptance was below the probe's one-millisecond resolution.
Each cell gives both repetitions in milliseconds.

| Backend | History | Reconnect interval (s) | Independent candidate (ms) |
| --- | --- | ---: | --- |
| SQLite | Completed registrations | 2 | 11, 11 |
| SQLite | Completed registrations | 15 | 10, 12 |
| SQLite | Resolved deferrals | 2 | 20, 31 |
| SQLite | Resolved deferrals | 15 | 21, 21 |
| PostgreSQL | Completed registrations | 2 | 11, 12 |
| PostgreSQL | Completed registrations | 15 | 11, 12 |
| PostgreSQL | Resolved deferrals | 2 | 21, 11 |
| PostgreSQL | Resolved deferrals | 15 | 11, 10 |

The [independent job sample journal](fixtures/deferred-recovery-index/independent-samples.txt)
has SHA-256 `d4d26006f75700b7b5c56897a272627a85149704c8e480bd678e0871cb69bfc7`.
The measured product diff has SHA-256
`c4446c6ee62f79abc7668d74a22454ca3f06d3584697bdff25bd3423295453a9`.
The first attempt stopped before measurements due to a compile error in
the test fixture. Its restricted original has SHA-256
`d9431ecdd3e5c42323d957e04910594d9535bb0b099d6c582c901f2e54d49577`.
The final restricted verification and measurement log has SHA-256
`5d99b544ee200560d3af8890d10089335f04b353b3579c048eb9b7938976ce9a`.

### Checksums for accompanying artifacts

- [measure-index.ts](https://github.com/Miraius-LLC/azami/blob/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/server/fixtures/deferred-recovery-index/measure-index.ts) — SHA-256 `6eb4340f9fc4fb10f934f7820e007d42d3db2f91210c9c9d7f7b7aa54c284963`.

## Decision

The candidates meet the two-second schedule target on both databases
for the measured histories. Deployment is pending. The lock times and
schedule latencies depend on the host, Ledger, and workload. The
schedule probe places the target ahead of historical evidence in the
index. The regression tests cover discovery and dispatch across pages.

## Revisit conditions

Repeat the same two- and 15-second reconnect cohorts if discovery
stops meeting the two-second target on either backend. To set a
maintenance window, run the explicit migration on a representative
copy with writers stopped and measure from quiescence to readiness.
Require the whole operation to fit the approved window.

### Cleanup

The disposable PostgreSQL listeners stopped. The database directories,
build targets, and worktrees for the initial comparison and candidate
reruns were removed after preserving the originals and journals.
