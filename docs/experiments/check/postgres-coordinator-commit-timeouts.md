+++
date = "2026-12-20"
topic = "check"
trial_kind = "diagnosis"
title = "Diagnose PostgreSQL commit timeouts in coordinator tests"
status = "On hold"
reason = "The baseline also stalls across databases on ext4. Both revisions waited on WAL under ext4, and none of the ten matched cohorts reproduced the deadline failure."
revisit_when = "Compare matched full PostgreSQL cohorts with transaction and device telemetry during the affected writes."
+++

# Diagnose PostgreSQL commit timeouts in coordinator tests

## Preregistration

Compare `ea18832babcc33140130063305d32d0704f93182` (A) with
`077e26c34602d2ce21be3d9872cc9167c24cf5fc` (B).
`postgres_coordinator_retries_role_additions` and
`postgres_coordinator_assigns_and_assignee_reads_and_reports_from_verified_panes`
share the same [CLI fixture](../../../apps/azami/tests/cli_smoke.rs).
They use separate databases and a 1,200 ms unary deadline.

Run six full PostgreSQL cohorts in ABBAAB order. Build both locked
sources with the unoptimized test profile and debug info disabled.
Select the complete PostgreSQL test set under the CI nextest profile
at its default parallelism. Preserve all deadlines, retries and
assertions. Continue collecting results after a test failure.
Use fresh PostgreSQL 19 clusters on ext4 with `fsync`,
`synchronous_commit` and `full_page_writes` enabled. If time permits,
run a separate tmpfs ABBA storage control with the same settings.

Measure PostgreSQL COMMIT duration and overlapping writes, WAL sync
timing, per-device waits, CPU I/O wait and host load. A matching
baseline failure establishes that the weakness predates the candidate.
Attribute a candidate-specific effect only with a repeatable difference
and a corresponding changed path. Preserve setup failures and separate
observations across a host restart.

## Prior observations

The first candidate workspace check passed 1,335 standard cases. Its
PostgreSQL phase stopped after 41 of 76 tests, with 38 passes and three
failures. Both target tests reported `client_outcome_unknown` while
running `abandon-fixture`. The SQLx COMMIT warnings were 1,150.381 ms
and 1,163.680 ms. A third test timed out waiting for a replacement
Server subscription to rescan a late commit.

The complete PostgreSQL rerun passed 74 of 76 cases. Both target tests
failed on the earlier Operator `team create`. SQLx timed COMMIT at
1,168.100 ms for Role additions and 1,166.585 ms for the Member Report
case. The warnings ended 0.46 ms apart. Fixture cleanup records place
the disposable data on ext4. Queue admission one-minute load was 19.97
for the full check and 12.18 for the retry. Another heavy queue
occupant overlapped each failure window. Historical per-statement
Server telemetry, PostgreSQL settings, and disk waits are unverified.

## Changed paths

The candidate uses an eligible synthetic agent label in both test
fixtures. The Team creation and Delivery abandonment handlers and
transaction boundaries stayed the same. The stock-session check adds
in-memory classification to the existing seating check. The owned
seating commit guard stayed the same and neither fixture uses it.
Worker negotiation adds in-memory capability checks. The new history
projection applies to recording a Delivery Receipt, so it does not
execute in initial Team creation. The database migrations and nextest
CI profile stayed the same.

- [Team creation and abandonment](../../../apps/server/src/run_commands.rs)
- [Worker negotiation and seating](../../../apps/server/src/workers/registry.rs)
- [Ledger transaction boundary](../../../packages/storage/src/ledger.rs)

## Conditions

The power loss interrupted a queue wait before the diagnostic build or
comparison started. The prior failure logs belong to the previous
boot. Both diagnostic archives were built from fresh targets after
restart with Rust 1.100.1 and nextest 0.9.154. The default nextest test
concurrency was retained on the 32-CPU Linux host. Both builds used the
same lockfile. PostgreSQL 19.0 used ext4 data, `wal_sync_method=fdatasync`,
and the same 26 empty CI databases on each run. Each cohort held one
shared queue slot. Other jobs could occupy the second slot.

The first archive setup stopped before any tests because a duplicate
check expected the metadata under a different name. Both extracted
archives passed the corrected metadata/remapping check. The nextest
binaries used the CLI from their own verified revision.

The main run's optional `pg_stat_activity` sampler did not parse.
The COMMIT durations and concurrency below use PostgreSQL statement
logs, and device and CPU sampling ran throughout. The active writer
sampler was corrected and checked before the separate storage control.

## Results

### Matched ext4 revision comparison

All six cohorts completed with 76 of 76 PostgreSQL cases passing.
There were no target failures or SQLx COMMIT warnings over one second.
The row order is the run order. Both duration columns show the
longest Server-side COMMIT in the dedicated target database, across
the complete test. The concurrency columns count SQL COMMIT
intervals at peak overlap during the corresponding longest COMMIT,
including the target COMMIT. Windows of simultaneous COMMIT are
inferred from logged end times and durations. Device flush await
and CPU I/O wait are peak one-second interval averages.

| Run | Revision | Passed / failed | Cohort max COMMIT (ms) | Roles max (ms) | Report max (ms) | Roles / Report concurrent COMMIT | Device flush await (ms) | CPU I/O wait (%) |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | A | 76 / 0 | 341.057 | 274.125 | 96.495 | 5 / 5 | 102.57 | 21 |
| 2 | B | 76 / 0 | 198.700 | 86.509 | 9.492 | 5 / 6 | 220.50 | 24 |
| 3 | B | 76 / 0 | 523.829 | 293.926 | 227.676 | 8 / 8 | 45.00 | 19 |
| 4 | A | 76 / 0 | 505.109 | 448.141 | 301.723 | 4 / 4 | 43.63 | 17 |
| 5 | A | 76 / 0 | 607.552 | 86.726 | 574.372 | 2 / 6 | 69.57 | 7 |
| 6 | B | 76 / 0 | 172.229 | 19.225 | 38.953 | 3 / 4 | 9.14 | 4 |

In run 3, the two target peaks ended in the same logged millisecond.
The longest COMMIT anywhere in the primary comparison was 607.552 ms, in
an A cohort. Baseline versus candidate COMMIT counts overlapped: 682–691
versus 676–692 for the Roles database and 638–643 versus 626–644 for
the Report database. There was no repeatable excess of COMMIT statements
on B in these fixtures. Aggregate PostgreSQL WAL fsync time was
10.998–16.624 s in A and 7.302–13.111 s in B. Boundary one-minute load
was 8.23–14.22. These per-cohort aggregates do not identify the exact
wait cause of an individual COMMIT.

In baseline run 5, COMMITs in four distinct databases ended at
00:23:42.101 UTC with durations of 570–592 ms. The sampled device
intervals around the event included 99.8% utilization and 69.57 ms
average flush wait. The data show a cross-database stall on the
baseline under I/O pressure. The device numbers aggregate all host
I/O and cannot identify the initiating process or one flush's duration.

### Storage control

All four additional cohorts passed 76 of 76 cases. SQL logging and the
corrected 50 ms activity sampler were enabled in every control.
The observed writers column is the peak sampled count of backends
with an active write or a granted row-exclusive lock.

| Order | Revision and data | Roles max COMMIT (ms) | Report max COMMIT (ms) | Observed writers | Total WAL sync (ms) |
| --- | --- | ---: | ---: | ---: | ---: |
| 1 | A ext4 | 215.393 | 240.551 | 7 | 17,035.254 |
| 2 | A tmpfs | 0.735 | 0.831 | 4 | 4.200 |
| 3 | B tmpfs | 1.278 | 0.783 | 5 | 4.601 |
| 4 | B ext4 | 113.478 | 101.695 | 7 | 9,514.060 |

For both revisions, the target backends with long ext4 COMMITs were
sampled in `WALWrite` or `WalSync`. Both revisions retained synchronous
commit and WAL sync on tmpfs. The marked difference in timed WAL sync
is consistent with storage latency contributing to the long COMMITs.
Host load varied over the four runs (boundary one-minute load
11.40–32.19), and each revision/storage combination ran once. This
control does not assign a causal effect size or reconstruct the old
1.17-second event.

## Decision

The revision comparison provides no evidence of a candidate-specific
write regression. Large cross-database COMMIT stalls already occur at
the baseline, and the controls observe waiting for WAL writes and
sync in both revisions on ext4. Shared resource contention may have
contributed to the original timeouts. The available logs leave their
cause undetermined. CPU scheduling and storage pressure at those
instants are unverified. The original roughly 1.17-second COMMIT did
not recur in the comparison. The existing 1,200 ms budget remains exposed to a shared
stall near that duration. Keep the existing test behavior and deadlines.
The storage result depends on the host, filesystem and competing I/O.

The restricted maintainer artifact
`2026-12-20-azami-postgres-coordinator-commit-timeouts` retains prior logs,
the post-restart cohorts, statements and activity samples, device and
queue telemetry, and the shell and Bun analysis scripts. Its
`SHA256SUMS` has SHA-256
`230c896256565bc1c46697bd51972701536c94890743ef55332f805db8239bfe`.
Contact the maintainers for access to the originals.

## Revisit conditions

On a recurrence, retain PostgreSQL statement timing and WAL wait
samples through the affected COMMIT together with the device interval
and host CPU wait. Repeat the full PostgreSQL cohort on the same
revision and storage settings with matched instrumentation. A
repeatable tip-only difference should identify a changed transaction
or wait before changing the implementation.
