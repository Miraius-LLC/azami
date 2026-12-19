+++
date = "2026-12-19"
topic = "cli"
trial_kind = "latency"
title = "Qualify targetless held Task waits after integration"
status = "In progress"
reason = "The post-integration latency, request cost, and explicit drain comparison is preregistered."
revisit_when = "Run the registered held-wait matrix against the pinned integrated revision and check its request and drain limits."
+++

# Qualify targetless held Task waits after integration

## Preregistration

Compare explicit targets (A) with omitted targets (B) using the same
instrumented build of `3758357f`. This isolates the invocation mode.
The [earlier PostgreSQL cost comparison](open-task-wait-cost.md) left
long idle, larger history, mixed workload, latency and drain open.
Use the [held-wait fixture](held-task-wait-fixture/scenario.rs) with its
synthetic verified panes, real CLI children and commit wake. The
[updated overlay](open-task-wait-qualification-fixture/instrument.ts)
adapts that fixture to the shared prepared read entry point.
Use Linux x86-64 and the Cargo test profile, with one matrix at a time
under the shared heavy-check queue. Use the fixture's fresh file-backed
SQLite Ledger on the development filesystem. PostgreSQL is outside this
cohort. Record the measured binary digests and effective host conditions
at launch. Pin runs to logical CPUs 0–7 on the physical Linux test host
(AMD Ryzen 9 9955HX, 32 logical CPUs, 54 GiB available to the OS,
CachyOS, kernel 7.3.6-3-cachyos, Rust 1.100.1). Run with no other
active queue holder at launch, and check for overlap after the run.
There is no cold build or TLS latency claim.

The entry points are `apps/azami/tests/cli_smoke.rs:5987` and
`apps/server/src/workers/formation_entry.rs:2153`. Both modes wait for
Results with a 45-second invocation deadline on the same eight open Tasks.
The selected Task is the last of the eight, with synthetic body
`Synthetic body readable after wait` and Command ID `watch-fresh`.
The fixture compares the exact Task ID, Report ID, kind and body, and
ignores display and cursor differences.

| Cohort | Fixture input and boundary |
| --- | --- |
| Long idle | No Reports during the first two full hold intervals. Commit after the third held empty read. Require at least 9 seconds from wait launch to commit. |
| Large history | Seed 256 Progress Reports round-robin over the eight Tasks. Commit a Result after the initial empty held read. |
| Mixed Reports | After the first held empty read, write 12 Progress Reports round-robin, 20 ms between writes, then commit the Result. |
| Immediate Result | Commit before starting the wait to verify the explicit single matched-body read and the two-RPC targetless path. |
| Explicit drain | Start 32 explicit waiters, send SIGTERM to the in-process Server once all have completed the initial held empty read, and measure signal-to-serve-return. Restart and require all 32 to read the expected body. |

Count waiter RPCs by procedure and Execute action. Exclude background
Worker heartbeats and the fixture's tagged Report writes. Count SQL
statements in waiter RPC spans, excluding transaction control. Count
the rows returned by the ledger range query feeding the history decoder.
These SQLite statement counts differ from the PostgreSQL exchange counts
in the earlier record. Commit-to-body latency is monotonic time from
the Server's successful commit immediately before the wake to the CLI
child returning with complete JSON stdout. Immediate-Result timing is
launch to child completion. The drain metric uses the same signal and
serve-return boundary as the historical qualification fixture.

Run a warm-up per arm and cohort. Run three A/A pairs and three A/B
pairs per comparison cohort, alternating A/B order. Drain uses one
warm-up and three explicit A/A pairs. Use a new fixture process and
Ledger per sample. The budget is 90 seconds per sample. Use
[the runner](open-task-wait-qualification-fixture/run.sh) with the
instrumented test and CLI binaries. Report nearest-rank p50/p95/p99
and the maximum absolute paired A/A difference. The tails are
descriptive with three samples per arm.

Require no extra target refresh, discovery or per-Task body RPCs.
Each comparison command should have one Prepare. Count targetless
snapshots separately from explicit reader-open and batched snapshots.
The immediate explicit path should return the body with exactly four
RPCs, including one body read for the matched Task. The explicit drain must complete within the existing two
seconds, allowing 100 ms for fixture exit overhead. Require all bodies
to match, positive SQL/decoder telemetry, and no observed authorization
loss or missed commit. Keep any observed cost differences in the record.
Treat paired time differences within A/A spread as inconclusive.
Keep failed samples and stop on an invalid body, missing boundary,
unexplained A/A count drift or a budget violation. A failed harness
setup may be corrected and rerun with its attempt recorded.

## Conditions

The compiled fixture SHA-256 is
`47f1e6e6133b49968e6e5ac9e621d0a74f881e467f57b5311264432768121a15`.
The CLI SHA-256 is
`36e527b29e81f9b688bb38b3fa07e282d26de7c64dc8ff2165b0ad91dec6bd4e`.

### Instrumentation correction before the restarted matrix

The first matrix stopped in the explicit idle warm-up with exit 101.
The Report body was correct, but the counter tried to tag the enclosing
RPC span from inside the handler and missed the writer marker. No
timing sample was emitted. Move the marker to explicit handler spans
and exclude their SQL through the tracing scope. Keep the workload,
pair order, budget and criteria. The restarted matrix uses fixture
SHA-256 `d225963a0d66089e4d920acb7aab29a458eaee653687300e83157eb8ebdb030e`
and CLI SHA-256
`a3668d2653d021baee88a9504c05e991180ed947c0d8054ae36066f021048ce3`.

The restarted matrix also stopped in the first explicit idle warm-up
(exit 101). The SQLx SQLite worker thread did not share the test
thread-local tracing dispatcher, so the row/statement check found no
usable SQL telemetry. Use one global dispatcher for the single test
process, as SQLite runs each connection on a separate worker thread.
The revised fixture SHA-256 is
`4d26afbd3c97a4d7265ad5eafb0cdbe06ce1429582c32923156573a0ef2d676c`.
The CLI digest from the first restart is unchanged.

## Results

Measurement pending.

## Decision

In progress. The checklist remains open during qualification.

## Revisit conditions

Repeat the same fixture and input matrix with isolated Linux resources
after changes to the wait, history or drain path.
