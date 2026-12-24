+++
date = "2026-12-24"
topic = "cli"
trial_kind = "latency"
title = "Worker service inspection and process exit latency"
status = "Adopted"
reason = "After exit notification, Worker restart reaches 92 ms at p95, Worker stop reaches 43 ms, and Node delete reaches 46 ms. Both Node add forms stay below 100 ms."
revisit_when = "Repeat with the same alternating sequence after changing the macOS service path."
+++

# Worker service inspection and process exit latency

> Historical fixture source at `0f062f052`: [`docs/experiments/cli/fixtures/service-pair`](https://github.com/Miraius-LLC/azami/tree/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/cli/fixtures/service-pair).

## Preregistration

Use release builds of `b091196c3` and the patched revision, with the
same isolated launchd label and opt-in manager spans. The primary
comparison alternates the binaries and reverses which version goes
first in each pair. Exclude a warm-up pair and collect at least ten
paired samples per command. Use earliest-to-latest CLI wall time,
sample counts, failures, nearest-rank p95, and the median. Record
host load. Use a separate, identically arranged A/A run to estimate
the repeatability of wall time under shared load.

Measure first local service installation from a saved enrollment,
repeat Node add, Worker restart with an aged service, Server stop,
and Server restart. Keep startup, waiting for the standard launchd
restart throttle to age, and fixture cleanup outside the corresponding
command samples. Server control commands return acceptance. Verify
exit or renewed readiness separately. Do not change timeout budgets,
ownership checks, or the stopped-job requirement.

## Implementation and boundaries

The existing macOS process manager waits for an exit notification
through the safe event interface in the workspace's Nix dependency.
It checks for an exit that races registration, uses the original
absolute timeout, and kills and reaps the child on failure. The same
wait is used for the local executable version probes. Linux retains
its existing child wait behavior.

In the first candidate, an unchanged Worker restart carries the
verified job into shutdown.
The stop loop still checks both ownership and process state. The final
observed stopped job selects kickstart or bootstrap, and a fresh owned
PID check after either action still gates success. Initial Node add
uses the owned job already returned by bootstrap verification for its
output. Repeated Node add retains the fresh inspection after the
managed activation call.

The timed Node add variants use an already enrolled protected-file
credential. First-time human enrollment is outside this experiment.
The Server tests call the real CLI over the fixture's private admin
socket. The CLI clock ends on acknowledgement. A separate clock extends
from launch to a new Ready instance or to process exit and marker
removal. Ready polling checks every 15 ms.

The manager spans time each launchctl child from launch through output
collection. The baseline spans include its polling delay. The
candidate observes each child's exit directly, so its spans approximate
the local launchctl work, including process creation and output
collection. The remaining CLI time subtracts those spans per sample.
That residual includes any Worker stop-poll interval, version probes,
local IPC and the Node credential exchange.

## Worker results

On macOS arm64, the Worker comparison used a disposable PostgreSQL
19.0 database and a dedicated GUI LaunchAgent. Each version was
measured once per pair, with five of the ten warm pairs starting on
each version. Both versions ran with the fixture's standard local
credential validation and a distinct Ready Worker PID after
restart. The one-minute load across the measured commands was
4.06–13.26. Loads at both boundaries are retained per command.

| Command | Warm per build | Failed before / after | Before p50 / p95 (ms) | After p50 / p95 (ms) |
| --- | ---: | ---: | ---: | ---: |
| Node add, registered credential and no local service | 10 | 0 / 0 | 299.28 / 326.15 | 67.16 / 82.25 |
| Node add, current service | 10 | 0 / 0 | 166.89 / 192.77 | 63.46 / 81.14 |
| Worker restart, aged service | 10 | 0 / 0 | 323.89 / 342.37 | 163.32 / 185.67 |

| Command | Launchctl calls before / after | Launchctl p50 before / after (ms) | After launchctl p50 / p95 (ms) | After remaining CLI p50 / p95 (ms) |
| --- | ---: | ---: | ---: | ---: |
| Node add, no local service | 9 / 8 | 249.83 / 31.59 | 31.59 / 46.07 | 33.96 / 43.00 |
| Node add, current service | 3 / 3 | 81.56 / 12.24 | 12.24 / 17.38 | 51.49 / 64.96 |
| Worker restart | 10 / 8 | 275.57 / 33.47 | 33.47 / 45.42 | 129.11 / 140.25 |

Percentiles are computed independently for each column. In all ten
candidate restarts, two `print` calls occurred between `kill` and
`kickstart`. Both calls were stop-loop checks, so the first still
saw the old PID and the existing 100 ms retry interval elapsed once.
The baseline also made two calls in that span, but the second was
the separate post-stop inspection. Its first stop-loop check came
after the slower child wait and already saw a stopped job. The
candidate's remaining restart latency therefore includes a 100 ms
Azami stop-confirmation interval. The launchctl children accounted
for 45.42 ms at p95, and the remaining CLI time was 140.25 ms at p95.
The age fixture avoids launchd's rapid restart throttle, which is
described in the [earlier restart trial](../startup/cli-cutover-coverage.md#worker-restart-follow-up).

## Server results

The Server cohort used its own PostgreSQL 19.0 database and private
administrator socket. One-minute load was 8.95–9.30. Both builds
acknowledged the control command and reached the expected terminal state
in every warm pair. Neither Server command invokes launchctl.

| Command | Warm per build | Failed before / after | CLI before p50 / p95 (ms) | CLI after p50 / p95 (ms) | Completion before p50 / p95 (ms) | Completion after p50 / p95 (ms) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Server stop | 10 | 0 / 0 | 10.25 / 10.88 | 10.24 / 11.02 | 18.46 / 33.34 | 16.94 / 21.12 |
| Server restart | 10 | 0 / 0 | 10.20 / 11.28 | 10.04 / 10.97 | 84.24 / 113.90 | 87.84 / 158.82 |

The Server comparisons do not establish a speed change. In this
cohort, the CLI acknowledged restart in about 10 ms, while draining,
starting again and reaching the polled Ready endpoint took longer.
The candidate does not modify this path.

## Paired comparison

Differences are the second arm minus the base arm in milliseconds,
regardless of execution order. A/A uses the base binary for both arms.
The A/A range describes three warm pairs and is a small control
sample. A/B uses ten warm pairs.

| Command | A/A observed range (ms) | A/B median difference (ms) | A/B observed range (ms) |
| --- | ---: | ---: | ---: |
| Node add, no local service | +3.14 to +10.27 | −240.18 | −257.23 to −216.86 |
| Node add, current service | −1.85 to +7.91 | −114.26 | −121.57 to −85.67 |
| Worker restart | −49.91 to −4.75 | −162.15 | −181.30 to −129.15 |
| Server stop | −1.15 to +0.68 | −0.02 | −0.77 to +1.17 |
| Server restart | +0.13 to +0.75 | −0.07 | −2.21 to +1.46 |

The largest absolute A/A difference was smaller than the smallest A/B
reduction for each Worker command. The Server acknowledgement deltas
were small, varied in sign, and are comparable to ordinary variation.
The control is therefore useful for the Worker latency conclusion
and has limited resolution for the Server commands.

## Qualification and verification

Both binaries qualified successfully with the disposable Worker and
Server. Two attempts at a combined cohort ended before its first
timed command. One Server startup reported authentication rejection
and the other reported an unreachable PostgreSQL endpoint. Neither
produced a sample. The independent Worker and Server cohorts then
completed with disposable PostgreSQL 19.0 on the same host. The
startup failures remain unexplained, and the successful cohorts use
their own independent Ledgers.

The first workspace check exposed a test's debug-format requirement
after the private startup helper began returning its verified job.
The assertion was adapted without adding debug output for the
manifest. The completed macOS `mise run check` passed 1,826 tests,
with 166 skipped and exit 0. OpenSpec passed 107 items. Tests cover
the short-lived child's exit status and termination and reaping on
timeout. The separate paired probes verified the local registrations,
a different Ready PID after each Worker restart, and exit or a
different Ready instance after the Server control commands.

See the [reproduction fixture](../fixtures/service-pair/README.md)
and [sample summary](../fixtures/service-pair/evidence/summary.tsv).
Raw warm-up and measured rows, load, phase spans, executable hashes,
and the [paired comparison](../fixtures/service-pair/evidence/paired.tsv)
are retained with the fixture.

## Ownership and PID review follow-up

Repeat the comparison with the original `b091196c3` release as the
baseline and both review fixes in the candidate. Run ten warm pairs
in alternating order after pair zero, with no parallel benchmark or
background load generator. Reuse the same release overlays and
disposable PostgreSQL 19 fixtures. Keep the earlier measurements
above as evidence for the candidate before the ownership and PID
fixes. Compare the post-review values separately.

The reviewed restart uses a fresh owned-job inspection immediately
before signaling and again before deciding whether to kickstart.
Kickstart requires a stopped job with no PID. An absent job goes
through bootstrap. The first installation checks the PID again
after preparing the result, using the local process identity reader.
It repeats the owned-job inspection only if that PID has disappeared.

The same-label replacement regressions fail on the original
candidate by recording a `kill` or `kickstart` action. The reviewed
candidate returns a definition conflict and records no action in
either case. The installation test verifies that the refreshed
stopped job replaces an expired running result and that a live PID
needs no extra manager inspection.

The comparison used macOS arm64 and independent disposable PostgreSQL
19.0 databases. No parallel benchmark or synthetic load ran.
The Worker cohort shared the host with unrelated activity. Its
one-minute load ranged from 1.52 to 9.96 during the warm samples.
The Server cohort ran at 1.40. Both arms completed every warm pair,
including the Worker PID or Server lifecycle checks.

| Command | Warm pairs | Before p50 / p95 (ms) | Reviewed minimum / p50 / p95 (ms) | Paired median change (ms) |
| --- | ---: | ---: | ---: | ---: |
| Node add, registered credential and no local service | 10 | 292.37 / 323.13 | 40.16 / 46.43 / 52.48 | −245.53 |
| Node add, current service | 10 | 181.39 / 187.99 | 43.83 / 45.06 / 50.81 | −135.95 |
| Worker restart, aged service | 10 | 324.31 / 344.43 | 142.60 / 173.95 / 208.35 | −153.00 |
| Server stop | 10 | 7.56 / 8.18 | 6.99 / 7.50 / 8.23 | −0.05 |
| Server restart | 10 | 7.72 / 8.25 | 7.19 / 7.63 / 8.16 | −0.02 |

| Command | Launchctl calls before / reviewed | Reviewed launchctl p50 / p95 (ms) | Reviewed remaining CLI p50 / p95 (ms) |
| --- | ---: | ---: | ---: |
| Node add, no local service | 9 / 8 | 19.70 / 22.28 | 26.94 / 31.30 |
| Node add, current service | 3 / 3 | 6.78 / 8.49 | 38.28 / 42.32 |
| Worker restart | 10 / 10 | 47.81 / 64.85 | 126.84 / 143.50 |

Each reviewed restart made three inspections between `kill` and
`kickstart`, including the fresh ownership check before kickstart.
The two stop-loop inspections account for one existing 100 ms
stop-confirmation interval. The independently calculated p95 values
for launchctl and the remaining CLI work do not add to the whole-command
p95. At ten samples, the nearest-rank p99 equals the reported p95.

All Worker pair reductions exceed the largest absolute difference in
the earlier three-pair A/A control for the same command. The paired
Server acknowledgement differences fall within ordinary variation.
Server stop completion was 10.48 / 12.56 ms before and 10.49 /
16.15 ms after, at p50 / p95. Server restart completion was 50.32 /
63.64 ms before and 53.16 / 60.46 ms after.

The macOS Worker service test group passed 31 tests with 3 ignored.
The broader workspace result above applies to the first candidate.
The fixture launchd label and disposable database containers were
absent after the reviewed cohorts. See the [sample summary](../fixtures/service-pair/evidence/review-summary.tsv),
the raw [Worker](../fixtures/service-pair/evidence/review-worker.tsv) and
[Server](../fixtures/service-pair/evidence/review-server.tsv) samples,
the [paired differences](../fixtures/service-pair/evidence/review-paired.tsv),
the [release fingerprints](../fixtures/service-pair/evidence/review-binaries.txt),
and the [evidence checksums](../fixtures/service-pair/evidence/SHA256SUMS).

## Worker exit notification follow-up

Compare the reviewed revisions before and after adding a Worker exit
watch. Use the same macOS release overlays, isolated launchd label and
disposable PostgreSQL 19 database. Measure both Node add forms, Worker
restart, Worker stop, and Node delete. Run ten warm pairs with alternating
order after pair zero. Run separate baseline-only pairs to describe
ordinary variation and retain each arm's load and manager spans.

The hypothesis is that exit notification eliminates the first 100 ms
wait after SIGTERM. Confirm that exit only wakes an ownership inspection
and that the operation still requires a stopped job without a PID or an
absent job. Recheck the process birth stamp after registering the watch.
A missing watch or notification retains the existing bounded inspection
schedule. Existing inspection and timeout rules stay in effect.

The baseline was the reviewed revision, `44c31760e`. The candidate
was `666762885`, with both arms built as instrumented releases. The
macOS arm64 and disposable PostgreSQL 19.0 setup used one foreground
sample at a time. One-minute load ranged from 1.01 to 3.77 across
the ten warm pairs. There were zero failures. A/A has three warm
pairs, using a separate container with the same fixture.

| Command | Before p50 / p95 (ms) | After p50 / p95 (ms) | A/B median change (ms) | A/A observed range (ms) |
| --- | ---: | ---: | ---: | ---: |
| Node add, registered credential and no local service | 40.75 / 80.41 | 40.75 / 56.61 | −0.29 | −3.82 to +2.16 |
| Node add, current service | 44.49 / 63.64 | 43.53 / 55.54 | −0.99 | −5.23 to +2.02 |
| Worker restart, aged service | 192.18 / 202.83 | 85.50 / 92.04 | −106.06 | −7.84 to +2.13 |
| Worker stop | 130.15 / 134.06 | 23.74 / 43.03 | −105.45 | −4.33 to +0.29 |
| Node delete, running service | 138.39 / 146.06 | 30.79 / 45.53 | −107.80 | −9.23 to −1.31 |

| Command | Launchctl calls per arm | After launchctl p50 / p95 (ms) | Remaining CLI p50 / p95 before (ms) | Remaining CLI p50 / p95 after (ms) |
| --- | ---: | ---: | ---: | ---: |
| Worker restart | 10 | 45.33 / 49.19 | 133.54 / 142.83 | 39.71 / 42.85 |
| Worker stop | 6 | 12.05 / 23.06 | 114.81 / 117.82 | 11.60 / 19.97 |
| Node delete | 11 | 23.82 / 36.95 | 108.20 / 109.75 | 6.98 / 8.57 |

All paired reductions for the three stop paths exceed their A/A
variation. They retain the same number of launchctl calls, and the
time outside those calls falls by roughly 100 ms at the median.
Both Node add median differences are within A/A variation. The
sample sizes make the p95 descriptive.

The fixture confirmed Worker restart reached Ready with a new PID,
Worker stop kept its registration with a stopped job and no PID,
and Node delete removed its registration. The focused service tests
passed 76 cases with 4 ignored, including rejection of a changed
process birth stamp and exit notification from a real local child.
Both cohorts released their launchd label and database containers.
See the [summary](../fixtures/service-pair/evidence/stop-summary.tsv),
[paired differences](../fixtures/service-pair/evidence/stop-paired.tsv),
[A/A samples](../fixtures/service-pair/evidence/stop-aa.tsv),
[A/B samples](../fixtures/service-pair/evidence/stop-ab.tsv),
and [release fingerprints](../fixtures/service-pair/evidence/stop-binaries.txt).

## Server restart executable preflight and Claude terminal readiness

Remeasure at merged revision `9f71651b3` on macOS arm64. Run the
Server fixture on disposable PostgreSQL 19 with the same release
in both arms, one warm-up pair and five timed pairs. Retain the ten
restart samples for CLI acceptance and a changed instance marker
with a successful readiness response. Compare the historical rows
by boundary and treat different cohorts as descriptive.

For Claude readiness, use the same clean release and PTY runner as
the Codex fixture. The isolated shell substitute for Claude sends
the launch-scoped SessionStart hook and announces that it can read
the foreground PTY. Measure invocation to that announcement. Send
one input line and require the substitute to acknowledge the read
and Azami to verify startup. Finish the waiting launcher with
Ctrl+C. Record ten samples after the first invocation. Compare the
readiness column with the original simulated Codex readiness
column. Report whole-command time separately. Neither the fixture
nor the samples cover real provider startup, login or model time.

All ten warm invocations succeeded in each cohort. The Server
one-minute load was 7.29–7.75. Server fixture readiness is polled
every 15 ms and requires both a new enrollment instance marker and
a successful local readiness response. The preflight runs the target
executable with `--version` before the acceptance response.

| Boundary | Warm n | Minimum (ms) | p50 (ms) | p95 (ms) |
| --- | ---: | ---: | ---: | ---: |
| Server restart, CLI acceptance | 10 | 12.94 | 13.11 | 13.40 |
| Server restart, new Ready | 10 | 54.49 | 55.31 | 56.23 |
| Claude, scripted foreground PTY ready | 10 | 25.67 | 26.15 | 26.91 |
| Codex, scripted PTY ready at the same revision | 10 | 25.42 | 27.13 | 30.39 |
| Codex, scripted PTY ready in the earlier baseline | 10 | 21.05 | 22.39 | 24.05 |

The Claude one-minute load was 6.24. The current Codex control ran
at 5.14. Both used isolated profiles and sequential cohorts. The
historical Codex 82.82 / 87.68 ms p50 / p95 measures the entire
command including scripted exit. The corresponding ready boundary
uses the historical fixture's `ready_ns` column. Claude's complete
fixture command took 26.92 / 27.72 ms, including the scripted
termination of the waiting launcher. The two simulated providers
exercise different startup contracts. These measurements describe
the local launcher and its fixture, with real Claude and Codex
startup outside the measurement.

See the [Server samples](../fixtures/service-pair/evidence/server-preflight.tsv),
[Claude samples](../fixtures/service-pair/evidence/claude-ready.tsv),
[current Codex samples](../fixtures/service-pair/evidence/codex-ready-control.tsv),
and [release fingerprint](../fixtures/service-pair/evidence/server-preflight-binary.txt).
