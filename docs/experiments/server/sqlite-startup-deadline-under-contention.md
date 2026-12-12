+++
[[trials]]
date = "2026-12-12"
topic = "server"
trial_kind = "diagnosis"
title = "Diagnose the hosted SQLite additive-startup watchdog"
status = "On hold"
reason = "The hosted watchdog expired and the log has no phase timings to identify the pending operation."
anchor = "trial-hosted-sqlite-watchdog"
revisit_when = "If the hosted failure recurs, retain pool acquisition, lock wait, and cleanup timings from the same additive fixture with its existing 1,500 ms deadline and 3,000 ms watchdog."

[[trials]]
date = "2026-12-12"
topic = "server"
trial_kind = "diagnosis"
title = "Return SQLite startup timeouts without waiting for busy handler restoration"
status = "Adopted"
reason = "A gate on the SQLite worker reproduced a second wait after the timeout was known. Discard the affected connection instead of waiting for its original busy handler to be restored."
anchor = "trial-sqlite-timeout-cleanup"
+++

# SQLite startup deadline under contention

## Preregistration

Determine whether an additive-startup test that misses its outer
watchdog exposes a product wait after a migration deadline. Preserve
the test's 1,500 ms startup deadline and 3,000 ms watchdog, the
server's 10 s startup budget for database connection and migration,
and the shared old-image compatibility assertions. A retry or a
longer timeout does not satisfy this trial.

## Conditions

The hosted case ran the workspace test suite at the baseline. The
local case used a disposable file-backed SQLite ledger and a gate
on the connection worker to isolate post-timeout cleanup. The trial
rows record the machine conditions and the distinct sample counts.

## Results

### Hosted failure boundary

The [macOS arm64 platform check](https://github.com/Miraius-LLC/azami/actions/runs/48953381976)
at `c89c111c5011a2b421fc2b3a352dbe13eef40527` reported 566 passing
tests, one failing test, and 29 skips. Nextest recorded 3.028 s for
`sqlite::sqlite_additive_startup_preserves_the_previous_image`. The
test reached the assertion for the outer timeout and reported
`Elapsed(())`. The other platform job and plugin API check passed.

The [additive fixture](../../../packages/storage/src/migration_tests.rs#L245)
creates the ledger file, prepares the previous schema and sentinel
row, and acquires the competing writer before starting its watchdog.
The watchdog wraps the contended migration call. It can cover pool
acquisition, lock waiting, and final cleanup. Build time and initial
file creation are outside it. The failed log shows other test
completions around the failure but has no individual stage timings or
load and I/O samples. It does not identify which pending operation,
scheduler delay, or filesystem wait consumed the watchdog.

### Deterministic diagnosis

In the old SQLite implementation, the async startup deadline can
produce `StartupTimeout` while SQLx's SQLite worker is still occupied.
The adapter then awaits `PRAGMA busy_timeout` on that worker without
an outer startup deadline. The product has this same cleanup path
despite using a different startup budget. See the
[server startup budget](../../../apps/server/src/lib.rs#L43) and
[SQLite migration completion](../../../packages/storage/src/sqlite.rs#L85).

Extracting the completion logic without changing its behavior allowed
a focused test to pass an already determined `StartupTimeout` to that
logic. A SQLite progress hook traps any attempted restoration and
waits on a gate. The old code reached the gate before producing a
result. The fix returned `StartupTimeout` without sending that
restoration request. The test also verifies that the next pool lease
has the original busy timeout and lacks a temporary marker from the
discarded connection. This establishes a product path that could
overrun the requested startup deadline. It does not establish that
this path caused the particular hosted failure.

| Method and decision | Target | Baseline and candidate | Machine conditions | Result and sampling | Reason | Machine dependence | Originals (SHA-256) | Revisit conditions |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| <a id="trial-hosted-sqlite-watchdog"></a> Diagnose the hosted additive-startup watchdog; **On hold**. | At the baseline: `packages/storage/src/sqlite.rs:345–358`, `packages/storage/src/migration_tests.rs:245–259`, `apps/server/src/lib.rs:43,373–386`. | Baseline `c89c111c`. No matched hosted candidate in this record. | Hosted macOS 26.7.2 arm64, image `macos-26-arm64` version `20261130.0538.1`, Nextest 0.9.152, workspace run of 567 tests across 58 binaries. VM details, CPU allocation, and concurrent load were not recorded. | One failure, 3.028 s whole-test time. The 3,000 ms watchdog expired around a 1,500 ms test startup deadline. A/A and A/B: Not measured. | No stage timings identify the cause of this particular failure. | Undetermined for the observed failure. | Failed-job log `71d48d25d20ba957b8a171da27a6555783a7aa76c0df96d56c70a04a0afe95e0`. | If the failure recurs, retain phase timings from the same additive fixture and hosted platform check for pool acquire, lock wait, and cleanup. Keep the existing 1,500/3,000 ms limits and isolate phase timing from the build. |
| <a id="trial-sqlite-timeout-cleanup"></a> Gate the SQLite worker during attempted post-timeout restoration; **Adopted**. | Candidate `packages/storage/src/sqlite.rs:85–105,379–461`. | Baseline `c89c111c` with the behavior-preserving test seam; code candidate `8a3e95aa5f3e6d75ae221322faeaf3bd632e6a17`. | Local Apple M5 Pro, macOS 27.2.1 arm64, 18 logical CPUs, disposable file-backed SQLite, single connection in the test pool. One-minute load 0.94 at the candidate run; baseline load, CPU affinity, and other workloads were not recorded. | One RED invocation exited 101 when the worker accepted a restore request. The candidate's serial SQLite suite exited 0, 7/7 tests including the gated test and unchanged additive fixture. A/A spread and A/B elapsed performance: Not measured. | Return the known timeout and discard the connection whose busy handler was changed. The test detects an unexpected worker request without depending on how fast it executes. | The interaction depends on SQLite's connection worker. Host-specific duration is undetermined. | RED log `928da2275716859e642c7968e3f612ff342ca2a00b803871074d2bd4ed2d5569`; candidate suite log `acf300df97c9c92809aeaf58aeceef5a81b5d9938b78c74b294441db898948be`. | Revisit if timeout completion queues restoration again, a discarded connection returns to the pool, or the unchanged contended fixture stops preserving the previous image. |

For the focused regression, run
`cargo test --locked -p azami-storage --lib sqlite::sqlite_startup_timeout_does_not_wait_for_busy_handler_restoration -- --exact --nocapture`.
The candidate suite used the same package and library with the filter
`sqlite::` and `--test-threads=1`. These commands serve different
verification purposes and provide no speed comparison. See
[raw records and cleanup](../README.md#raw-records-and-cleanup) for
access to retained originals.

## Decision

Skip busy handler restoration when migration has already determined
`StartupTimeout`. SQLx closes the changed connection on drop rather
than making it available for reuse. Successful startup still restores
the original handler on the same connection. The existing explicit
rollback after a failed validation or schema operation still runs
before returning its result. A commit that fails with
`StartupTimeout` queues rollback before connection close. The caller
can receive the timeout while that queued rollback is pending, and
the closing connection stays out of the idle pool. This diagnosis did
not measure SQLite commit or rollback duration and adds no new time
limit around either operation.

## Revisit conditions

If the [hosted watchdog](#trial-hosted-sqlite-watchdog) expires again,
collect per-phase timings from the same fixture. Revisit the
[cleanup decision](#trial-sqlite-timeout-cleanup) if restoration is
queued after the timeout or the changed connection is reused.
