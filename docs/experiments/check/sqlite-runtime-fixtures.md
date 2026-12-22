+++
date = "2026-12-22"
topic = "check"
trial_kind = "wall"
title = "Compare SQLite Ledger fixture runtime under default parallelism"
status = "Adopted"
reason = "A private-cache WAL fixture preserves the production read and write overlap. Library test timings are descriptive."
+++

# SQLite Ledger fixture runtime

## Preregistration

Test whether replacing ordinary shared-cache memory Ledger fixtures with
private-cache files changes library test time. Preserve the behavior
assertions and report failed runs. The initial switch-only prototype compares
identical binaries at `def9793b7b8007c15b61348b66458a795601eeb7` with two A/A
pairs and three A/B pairs. The final comparison runs the previous passing
candidate `c5b3b6ed4df3420b26abd46fc946264192a2bd50` and the WAL change
accompanying this record. It measures three consecutive library passes for
each. Neither comparison uses time as the adoption criterion.

## Conditions

The test entry points are the locked debug Server and Storage libtest
binaries at default parallelism. Wall time excludes compilation and counts
fixture setup and teardown. Runs used the shared check slot on macOS 27.3,
arm64, 18 logical CPUs, Rust 1.100.1, with temporary files on local storage.
The two revisions were run in separate blocks. PostgreSQL tests remained
ignored. The final Storage suite adds two startup regressions. The previous
build ran the overlap regression separately for RED and excluded it from the
passing baseline measurements.

## Results

The [samples](sqlite-runtime-fixtures.tsv) include failures. The SHA-256
of the retained TSV is
`4a5bf6d02661156e709c7ee49193fc2fefb58560c7d6925af1aa4666a591831b`. During the
switch-only prototype, the largest A/A differences were 0.699 s for Server
and 0.015 s for Storage. The original deferred test failed in all three timed
memory samples and two of the three private-cache rollback-journal samples.
The Storage suite passed all samples of the prototype.

| Library | Previous median (s) | WAL median (s) | Previous passed / ignored | WAL passed / ignored |
| --- | ---: | ---: | --- | --- |
| Server | 5.441 | 5.585 | 155 / 28 | 155 / 28 |
| Storage | 3.309 | 3.775 | 88 / 57 | 90 / 57 |

All six final library passes and all six previous passing baseline passes
exited successfully. The timings describe the measured suites, with two
additional cases in the final Storage suite. They do not isolate fixture
setup cost.

For the final correctness probe, the old Server startup behavior let a
writer reach COMMIT and then fail with SQLite code 5 while the reader stayed
open. The new runtime policy completes COMMIT, preserves the old snapshot,
and exposes the committed change to a new read. Changing the journal after
releasing the migration connection also failed the existing simultaneous
start test. Retaining an exclusive SQLite lock led to a wait between competing connections. The final change serializes startup in the Server process
through the switch.

## Decision

Use the runtime journal for ordinary file-based Ledger fixtures and keep the
deferred test's original operation order. Retain explicit configurations
for SQL-only and specialized lock, journal, and rollback tests. Elapsed
times depend on the machine and are descriptive observations.

## Revisit conditions

Repeat on the native Linux and Windows check runners if their filesystem
placement or default-parallel test duration becomes a constraint.
