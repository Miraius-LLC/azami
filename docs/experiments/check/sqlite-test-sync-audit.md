+++
date = "2026-12-15"
topic = "check"
trial_kind = "diagnosis"
title = "Count disk sync calls in selected SQLite tests"
status = "On hold"
reason = "SQLite used no full sync calls in the sampled paths, and ordinary sync accounted for about 3% and 7% of the two slow smokes."
revisit_when = "Reopen if a slow test shows significant sync time attributable to repeated fixture preparation that its contract permits sharing."
+++

# Count disk sync calls in selected SQLite tests

## Preregistration

The question is whether sync calls in the slow test list come from
repeatable SQLite setup that could use a read-only seed. The
cross-repository motivating example reported 49,846 full sync calls
before a test-only fixture change and one afterward. Its timings and
fixture type are specific to that workload.

Run one diagnostic observation each of the file-backed coordinator
and foreground Worker smoke tests, storage migration and ledger
replay, and the in-memory deferred Delivery case. Run them one at a
time on the shared queue with its existing settings and new temporary
directories. Count ordinary `fsync` and `fcntl(F_FULLFSYNC)` calls
separately, preserving both calls and their results. Require the probe
load marker in each sample and a successful positive control with
one call of each kind. Treat cumulative call duration as descriptive,
since calls on different threads can overlap. Keep failed samples and
stop inference for an unverified process. A single observation has no
measured run-to-run spread.

Record whether the traced process owns the SQLite workload. Fully
isolated child environments can exclude the probe. A candidate
requires material sync work in repeatable setup and a test contract
that permits a pre-migrated starting database. Preserve migration,
writes, recovery, fault injection and the product sync policy.

A supplementary control traces the already built skills recovery test
once with its default disk-backed placement. This compares the direct
Rust file-write path with SQLite on the same host. It does not repeat
the [paired RAM disk trial](slow-test-fixture-trials.md#skills-scratch).

## Conditions

Baseline `2515244ddd07f48ad52435e737ee6e4d397c57e8` on Apple Silicon
macOS 27.2.1 with Rust 1.100.1. The accepted attempt waited 217 s
for an account-wide queue slot, then occupied it for 72 s. The
1-, 5- and 15-minute load averages on admission were 6.50, 7.81 and
9.13. The queue supplied eight Cargo jobs and eight nextest threads.
Cargo prepared the targeted test executables against the locked
dependency graph. Each sample invoked its selected test directly with
`--exact` in a fresh process. File-backed scratch was on local APFS.
The trace was injected only into the disposable test processes. No
save-path implementation or sync setting was changed.

The Rust probe forwards ordinary `fsync` and the full sync variant of
`fcntl` and logs call counts and direct syscall elapsed time. The
positive control observed one successful `fsync` and one successful
`F_FULLFSYNC` on the same disposable file. All observed calls in
the selected cases succeeded. The bundled SQLite library imports
the two interposed symbols. Its `full_fsync` in libsqlite3-sys
0.40.0's `sqlite3.c:44432` distinguishes a full flush from
ordinary sync. Azami's [SQLite connection](../../../packages/storage/src/sqlite.rs#L12)
uses the database URL and SQLx defaults. This diagnosis used the
existing test URLs. The two smokes
[start their server in the traced process](../../../apps/azami/tests/support/mod.rs#L38).
Their CLI child environments are cleared, so calls solely in those
children are outside the count.

The initial trace build failed on an assembler-local label requirement.
The next attempt validated the probe and built the CLI and storage
executables, but the standalone server test build lacked Tokio's
`test-util` feature. The accepted attempt explicitly enabled that
feature for the standalone server test and retained the workspace source.

## Results

Each row is one observation and each test passed. SQLite ordinary
calls include database and journal files and the matching directory
flushes. Non-ledger calls are shown separately. There was no matched
wall-time comparison.

| Case | Case wall (s) | SQLite ordinary sync calls / cumulative ms | SQLite full sync calls | Other full sync calls / cumulative ms |
| --- | ---: | ---: | ---: | ---: |
| [Coordinator and reports](../../../apps/azami/tests/cli_smoke.rs#L3092) | 14.18 | 140 / 430.589 | 0 | 2 / 8.704 |
| [Foreground Worker output](../../../apps/azami/tests/worker_connection/running.rs#L84) | 4.59 | 192 / 321.078 | 0 | 24 / 203.559 |
| [Create and migrate file](../../../packages/storage/tests/storage.rs#L37) | 0.11 | 4 / 1.445 | 0 | 0 / 0 |
| [Reopen and replay ledger](../../../packages/storage/tests/storage.rs#L99) | 0.50 | 48 / 73.217 | 0 | 0 / 0 |
| [In-memory deferred Delivery](../../../apps/server/src/workers/tests.rs#L3152) | 7.49 | 0 / 0 | 0 | 0 / 0 |
| [Skills staging recovery](../../../apps/cli/src/skills/tests.rs#L219) | 6.72 | 0 / 0 | 0 | 255 / 2,005.995 |

The two slow smokes spent roughly 3% and 7% of case wall time in
summed SQLite sync durations under these conditions. The migration
control generated four ordinary calls in total. The foreground case
starts a fresh database for each of its twelve terminal and language
combinations, but the sample aggregates setup with the later writes.
The elapsed times are machine-dependent, and larger sync shares under
other storage loads remain unmeasured.

The skills control reproduces the 255 calls seen at the Rust
`sync_all` boundary in the paired trial and identifies the calls as
`F_FULLFSYNC`. It covers the real interrupted install, update and
uninstall paths. It does not indicate how much of the time would be
eliminated by sharing their setup on a disk-backed run.

### Originals and cleanup

The worktree's product and test sources were untouched. Completed
samples removed their disposable directories and all probe processes
exited. The normal target outputs and originals were retained.
Authorized readers can request the restricted artifact
`do9-sync-audit` from the maintainers. Its 22-file manifest
SHA-256 is
`1c054719781f92e5078f695b77f0b29a3e2a13b77270ee8488b94a2be6875558`
and the accepted queue log SHA-256 is
`9ff6d275508a326e340cb5b3707c1ef5dcc28f651cc08d20a5b3a67cf0a169de`.

## Decision

**On hold.** The observed SQLite sync costs do not justify a shared
seed experiment for these cases. The memory-backed case already avoids
filesystem sync. Keep real storage operations in the migration and
replay checks. The separate targeted RAM placement already addresses
the confirmed skills full sync path. No new fixture reuse trial was
registered.

## Revisit conditions

If a repeatedly slow disk-backed case logs substantial sync time,
split the trace at fixture preparation, startup and live writes. A
candidate needs repeated, materially expensive setup and a test whose
contract accepts a prebuilt starting state. In that case compare the
current fixture with one closed, immutable seed published atomically,
charging its construction to the same trial and cloning it for every
mutating or fault-injection case. Use sync calls as the primary metric,
verify the selected path in the log, and preserve live migration,
write and failure assertions.
