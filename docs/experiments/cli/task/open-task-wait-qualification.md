+++
date = "2026-12-19"
topic = "cli"
trial_kind = "latency"
title = "Qualify targetless held Task waits after integration"
status = "Adopted"
reason = "Targetless waits used no Task refresh or per-Task RPC, and explicit waits retained the four-RPC immediate path and the drain budget."
+++

# Qualify targetless held Task waits after integration

> Historical fixture source at `0f062f052`: [`docs/experiments/cli/open-task-wait-qualification-fixture`](https://github.com/Miraius-LLC/azami/tree/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/cli/open-task-wait-qualification-fixture), [`docs/experiments/cli/held-task-wait-fixture`](https://github.com/Miraius-LLC/azami/tree/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/cli/held-task-wait-fixture).

## Preregistration

Compare explicit targets (A) with omitted targets (B) using the same
instrumented build of `3758357f`. This isolates the invocation mode.
The [earlier PostgreSQL cost comparison](open-task-wait-cost.md) left
long idle, larger history, mixed workload, latency and drain open.
Use the [held-wait fixture](../held-task-wait-fixture/scenario.rs) with its
synthetic verified panes, real CLI children and commit wake. The
[updated overlay](https://github.com/Miraius-LLC/azami/blob/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/cli/open-task-wait-qualification-fixture/instrument.ts)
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
ignores display and cursor differences. The body SHA-256 is
`6e549000cc96663b5c1e79a747c6b1a311c4b6ba4bce03c3f501131245a74cfc`.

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
[the runner](../open-task-wait-qualification-fixture/run.sh) with the
instrumented test and CLI binaries. Apply the overlay with Bun from a
disposable checkout root, then build with
`cargo test --locked -p azami --test cli_smoke --no-run -j8`. Set
`WAIT_TEST` to Cargo's reported test executable, `AZAMI_BIN` to the matching
CLI, and `EVIDENCE` to a new output directory before running the shell
runner under `taskset -c 0-7` and the shared queue.
Report nearest-rank p50/p95/p99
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

The measured matrix ran on an ext4 filesystem. The one-minute load was
2.61 at queue acquisition and 1.70 immediately after. No other queued
heavy check acquired a slot during the 307.558-second lease. Ordinary
host processes and background virtual machines were active. Wait timing
is specific to this host and cohort.

All 63 fixtures in the final matrix exited 0. That includes eight
comparison warm-ups, 48 measured comparison invocations, one explicit
drain warm-up, and six measured explicit drains. The two earlier
warm-ups exited 101 with no usable timing. A/A RPC, SQL and decoded-row
counts agreed for every comparison cohort.

| Cohort | Explicit RPCs / SQL / decoded rows | Omitted RPCs / SQL / decoded rows |
| --- | ---: | ---: |
| Long idle | 6 / 18 / 165 | 5 / 18 / 164 |
| Large history | 6 / 18 / 1,701 | 3 / 14 / 1,134 |
| Mixed Reports | 17 / 64 / 986 | 3 / 38 / 536 |
| Immediate Result | 4 / 12 / 84 | 2 / 10 / 56 |

Each invocation used one Prepare. Explicit waits opened one reader,
used batched snapshots, and fetched the matched body once. Omitted
targets used only open-wait snapshots after Prepare. Neither mode
requested a Task list or refreshed IDs. The mixed cohort generated
more internal SQL than the empty cohort even in omitted-target mode,
whose RPC count stayed at three. The RPC observation distinguishes the
waiter's Prepare and Execute actions from its fixture writers.

| Cohort | A/A absolute spread, ms | Explicit A/B p50 / p95 / p99, ms | Omitted A/B p50 / p95 / p99, ms | Median paired change, ms |
| --- | ---: | ---: | ---: | ---: |
| Long idle | 2.65 | 11.61 / 12.16 / 12.16 | 6.40 / 6.96 / 6.96 | −5.34 |
| Large history | 7.92 | 28.20 / 28.78 / 28.78 | 16.89 / 25.43 / 25.43 | −10.09 |
| Mixed Reports | 0.34 | 9.17 / 27.97 / 27.97 | 5.97 / 7.39 / 7.39 | −3.20 |
| Immediate Result | 2.60 | 22.55 / 24.49 / 24.49 | 19.00 / 20.78 / 20.78 | −3.13 |

The first three rows measure commit-to-body. The fourth measures CLI
launch to body with a precommitted Result. Each A/B arm has three
samples. Nearest-rank p95 and p99 are their observed maxima. Individual
pair differences for idle, history and immediate Result sometimes fell
within A/A variation. The mixed-Report explicit maximum came from one
sample. The evidence qualifies the paths and their cost in this fixture.
The observed tails describe these samples.

The six measured explicit drains with 32 active holds took 15.06–27.35
ms. Nearest-rank p50/p95/p99 were 18.22/27.35/27.35 ms. Maximum absolute
paired A/A variation was 8.32 ms. The Server exited successfully and
all 32 readers obtained the expected body after restart in each sample.
The measured drain stayed within the existing two-second budget.

### Original data

The columns of `WATCH_SAMPLE` are cohort, arm, waiter RPCs, SQL
statements, decoded rows, reader opens, explicit batches, open snapshots,
matched-body reads, commit-to-body nanoseconds, and launch-to-body
nanoseconds. The commit-to-body field is zero for the immediate cohort,
which uses launch-to-body. `WATCH_DRAIN` records nanoseconds and the
number of successful readers after restart.

| Journal | SHA-256 |
| --- | --- |
| [Completed SQLite comparison](../open-task-wait-qualification-fixture/sqlite.txt) | `0aa534b51ddb648c74ad028ec6222ab59a853220c066c6fd55bd1a8cfe243898` |
| [Stopped writer-counter attempt](../open-task-wait-qualification-fixture/matrix.txt) | `4d41f028e2cc28d942fa9290529e45f68f17b04d2969ee126422607e0e079db8` |
| [Stopped SQLite-dispatcher attempt](../open-task-wait-qualification-fixture/restarted.txt) | `2d54a0cffaab77d2cf976598f6fd8f32809cf32f278bbdcd2d2b5463128fb2d1` |

The full per-process logs and queue journal are retained as restricted
originals. Request them from the project maintainers with this record
and manifest SHA-256
`0a4d031665dcfa5987b87f7a37986d49fe26f18850874fdc76e774e9f4f7c703`.
The completed fixture released its processes and the queue slot. The
sample directories contained no remaining Ledger databases.

## Decision

The registered checks support closing the held-wait qualification.
Keep the integrated targetless wait and the explicit reader/batch/body
path. The decision rests on the observed request shapes, exact Report
bodies and graceful drain. SQLite counts are measurements of this
fixture. PostgreSQL and TLS latency were outside the experiment.


## Revisit conditions

Repeat the same fixture and input matrix with isolated Linux resources
after changes to the wait, history or drain path.
