+++
date = "2026-12-24"
topic = "cli"
trial_kind = "latency"
title = "Baseline installed CLI command latency"
status = "On hold"
reason = "The installed read and isolated write baseline is recorded. Interactive and service-manager routes still need comparable fixtures."
revisit_when = "Use equivalent authorization and isolated provider or service-manager fixtures for the open coverage rows. Rerun the measured forms unchanged after the CLI cleanup."
+++

# Installed CLI command latency baseline

## Preregistration

Time process launch through exit for the installed arm64 CLI at
`8fbcc3d63926dc0096db73a913e226ecbea0883f`. The experiment branch
starts from `ac17edf416578d4ca6be3b562c836cb0fdd96e22`.
The public inventory starts at `azami --lang en help` and follows
its setup help and each listed group. The hidden recovery command
linked from setup is also in scope. Aliases share a canonical case.
Record help as a distinct local form, and distinguish successful
execution, authorization refusal, timeout, and unmeasured execution.

Each case attempts one first observation and 20 subsequent observations
in serial order. The first observation is the first invocation of
that case in the sequence, with a new process and ordinary host
caches. The deployed Server and Worker remain serving. Each
attempt has a new CLI process. Report success separately from refusals
or timeout. Use nearest-rank p95, median and min–max for the later
observations. There is one first observation, so no first-sample
distribution. Collect a second warmed median from each half as an
indication of within-run variation.

Read-only application commands use the existing Member seat and its
normal HTTPS origin. Publish no arguments containing actual Team IDs,
paths, hostnames, body text or credentials. Side-effecting calls use
fresh owned loopback fixtures with SQLite WAL or PostgreSQL 19. Issue
distinct command IDs and preserve fixture assertions. Never use the
installed login service, the real provider, or the everyday Ledger
for a write case. Report explicit gaps where there is no safe fixture
or comparable finite completion point. Retain failure samples and
record the reason. Historical comparisons are descriptive when
the fixture or timing boundary differs. There is no candidate change
or adoption threshold.

## Conditions

The measurement host was shared macOS arm64, Darwin 27.3.0, with
18 logical CPUs and Rust 1.100.1. The live series ran serially in the
shared check queue. Host one-minute load was 20.85 at the beginning
and 29.44 at the end. A release fixture build shared the host during
part of the series. The remote Server load was unobserved. Installed
CLI and running Worker reported the pinned revision. Installed CLI
SHA-256 was
`4e0a27b4324838d6cc3baebec6d3e5ff74f10c2c50b6fad32fe4e04d9543baa1`.

The isolation fixture used an optimized Server built from the
installed revision, a synthetic Herdr socket and one enrolled Worker
protocol peer. It used the installed CLI executable by absolute path
in a scrubbed environment. SQLite used its regular on-disk fixture.
PostgreSQL 19.0 ran in a disposable arm64 container with a dynamic
loopback port. Formation command setup was excluded from the clocks.
The overall fixture grows by a bounded number of Events each round.
Both backends started from empty synthetic Ledgers. The TLS admin test
uses separate fresh Ledgers per round so the enrollment capacity does
not spill into the next sample.

## Results

The [coverage matrix](fixtures/command-latency-baseline/coverage.tsv)
maps each of the 63 public or explicitly advertised leaves to a runtime
case or a reason for its gap. All 63 detailed-help cases returned
success, 21 times per case. There are 47 leaves with a successful
or ready runtime observation, four with only a refusal recorded,
and 12 with help only. See [the fixture guide](fixtures/command-latency-baseline/README.md)
for the raw data, per-command summaries, and reproduction commands.
Warm range and the medians of both ten-sample halves describe
within-run variability. A/A across independent deployments is unmeasured.

### Live Member seat

| Command | First (ms) | Warm n | p50 / p95 (ms) | Warm range (ms) | Exit |
| --- | ---: | ---: | ---: | ---: | ---: |
| Root help | 5.833 | 20 | 6.569 / 7.681 | 5.673–7.908 | 0 |
| Version | 5.252 | 20 | 5.634 / 6.862 | 5.031–7.473 | 0 |
| Team show | 23.446 | 20 | 22.299 / 138.773 | 17.776–230.986 | 0 |
| Team list, Member refusal | 45.819 | 20 | 23.953 / 136.004 | 18.487–231.134 | 6 |
| Member show | 132.645 | 20 | 17.915 / 124.960 | 15.518–129.738 | 0 |
| Member list | 16.428 | 20 | 19.472 / 129.706 | 16.735–129.758 | 0 |
| Pane list | 16.168 | 20 | 15.777 / 123.240 | 15.120–124.184 | 0 |
| Task list | 16.883 | 20 | 17.501 / 235.333 | 15.079–237.356 | 0 |
| Task read | 22.922 | 20 | 22.838 / 126.462 | 19.995–240.139 | 0 |
| Task wait, existing Result | 150.918 | 20 | 143.726 / 560.403 | 30.867–592.070 | 0 |
| Task wait, deliberate 1 s timeout | 1,009.281 | 20 | 1,009.380 / 1,013.662 | 1,008.099–1,014.492 | 7 |
| Message history | 20.903 | 20 | 18.468 / 133.357 | 16.159–134.246 | 0 |
| Sent Message list | 122.773 | 20 | 17.503 / 128.758 | 15.512–129.365 | 0 |
| Worker status | 302.067 | 20 | 490.585 / 765.514 | 185.005–812.090 | 0 |

The read results show substantial variation between calls, including
successes above 120 ms in several command families. This series
measures whole process time. It cannot apportion those tails to
local context, HTTPS, Server work or release-profile scheduling.
The Member team's directory authorization returned
`team_actor_required`; the separately isolated Operator rows cover
the successful command. The wait rows distinguish an already recorded
Result and a deliberately pending Task with a one-second CLI deadline.
That timeout is an input, not a tail percentile for successful wait.

### Selected isolated successful writes

Each cell below is the warm median / p95 in ms, 20 observations per
backend. First observations, min–max and all other cases are in the
evidence summaries.

| Operation | SQLite | PostgreSQL 19 |
| --- | ---: | ---: |
| Task create | 10.459 / 14.409 | 24.416 / 101.464 |
| Task write, Progress | 9.258 / 16.294 | 23.777 / 120.754 |
| Task write, Result | 10.150 / 16.991 | 25.114 / 98.273 |
| Task close | 9.368 / 21.502 | 23.784 / 59.078 |
| Task cancel | 9.688 / 24.287 | 25.546 / 66.126 |
| Message write to Member | 10.595 / 25.867 | 34.981 / 80.318 |
| Team create | 10.121 / 19.963 | 32.692 / 65.770 |
| Team close, no subscription | 5,014.677 / 5,021.233 | 5,043.686 / 5,109.525 |
| Team close, subscribed window and receipt | 116.727 / 118.530 | 160.719 / 211.420 |
| Server start to Ready | 18.650 / 18.931 | 39.016 / 42.267 |
| Worker start to authenticated Node marker | 32.584 / 33.094 | 33.661 / 34.727 |

The foreground startup rows time process launch through readiness.
They use a 15 ms observer interval and exclude fixture shutdown.
The Server opens an already migrated Ledger. The Worker starts
with a seeded credential and imports the fixture CA before timing.

### Team close with a subscribed window

The no-subscription samples are the worst case of the intentional
pre-close notice policy. The Server allows up to five seconds for the
window to acknowledge before Team closure. The product decision on
2026-12-24 retained that behavior.

The subscribed cohort uses the same one-seat shape and pinned
release. A fixture Worker advertises direct delivery and an observed
window ID, subscribes before measurement, and responds to the actual
notice offer. Each sample checks the Server's `received` status for
that notice and an empty list of unconfirmed Roles. This represents
an available receiving window with a prompt acknowledgement. Human
or provider time inside the window is outside this fixture. An
explicit unique close command ID makes the notice traceable.

| Backend | First (ms) | Warm n | p50 / p95 (ms) | Warm range (ms) |
| --- | ---: | ---: | ---: | ---: |
| SQLite | 120.719 | 20 | 116.727 / 118.530 | 114.218–120.126 |
| PostgreSQL 19 | 151.315 | 20 | 160.719 / 211.420 | 139.310–244.090 |

All 42 closes succeeded with a confirmed receipt. Under this schedule
the Server's existing 100 ms receipt-status poll can contribute to
the observed round-trip time. This trial does not instrument that
interval separately.

### Earlier improvements and current observations

The table separates results with the same qualitative signature
from comparisons that change the host, transport, authority, history
size, timing boundary or workload. A smaller median in an unmatched
fixture does not attribute a cause.

| Prior record | Historical result | Current baseline | Assessment |
| --- | --- | --- | --- |
| [Early help dispatch](cli-runtime-startup.md#trial-help-and-version) | Adopted on paired instruction and elapsed-time gates. | Root help 6.57 / 7.68 ms, version 5.63 / 6.86 ms. | Local path is still short. Instruction counts and a paired old-binary comparison were unmeasured here. |
| [Long-history live reads](../storage/live-read-latency.md#results) | Team show 481 / 737 ms and Task list 464 / 588 ms in the instrumented live cohort. | 22.30 / 138.77 and 17.50 / 235.33 ms on this live seat. | Median and p95 are lower. Team cardinality, load and build differ. |
| [Committed history reuse](../storage/committed-history-reads.md) | Warm Event decode counts fell from 75,414 to 0 for Team show, 75,408 to 0 for Task list and 150,828 to 0 for Task read. | The matching current p50 values are 22.30, 17.50 and 22.84 ms. | Low medians are consistent with less replay. Decode counts were unmeasured on the deployed Server. |
| [Seated lists](seated-list-entry.md#results) and [Task completion](seated-task-completion-entry.md) | 3 connections / 7 RPCs became 1 / 2 on their fixtures. The [older census](all-commands-census.md#results) measured PG task close at 146.3 / 337.1 ms for its base condition. | Task close on fresh PG 23.78 / 59.08 ms; live Member and Task list 19.47 and 17.50 ms p50. | Shorter wall time in the fresh fixture. Counts and older long-history workload were unmeasured on this revision. |
| [TCP_NODELAY](tcp-nodelay-routine-reads.md#results) | Loopback Member list 51.21 → 10.42 ms, Member show 92.66 → 11.09 ms, Task list 51.42 → 10.60 ms at p50. | Deployed HTTPS 19.47, 17.92 and 17.50 ms p50. p95 is 124.96–235.33 ms across the three cases. | The old median gap is absent in these medians. The cause of the current tails remains unmeasured. |
| [Held Task wait](held-task-wait-qualification.md#results) | 34.2 → 31.3 ms median in its report-arrival check; that comparison starts after the waiter opens. | 143.73 / 560.40 ms from process launch to receipt of an already recorded Result. | **Follow up.** The current path has a measurable tail. The report-arrival boundary differs. |
| No-subscription Team close, R27 record in `67a60262b:docs/experiments/server/team-close-notice-wait.md` | R27 experiment 5,036.09 / 5,046.38 → 30.45 / 46.18 ms. Its candidate was on the separate review branch. | 5,014.68 / 5,021.23 ms on SQLite and 5,043.69 / 5,109.53 ms on PG without a subscription. Subscribed with receipt, 116.73 / 118.53 and 160.72 / 211.42 ms. | The current policy retains the no-subscription upper bound. The old experiment used two seats, while these cohorts use one auxiliary seat. |
| [First Message wake](../server/fixed-wait-survey.md#first-message-through-the-worker) | Provider input 929.5 → 51.5 ms in the wake trial. | CLI write 10.60 / 25.87 ms on SQLite and 34.98 / 80.32 ms on PG. | Provider input and Receipt arrival were unmeasured. CLI return measures a different boundary. |

The original R27 exit 9 was absent from the two no-subscription
cohorts. The subscribed cohorts completed promptly once the Worker
confirmed the notice.

## Decision and repeat conditions

Keep this as a partial baseline. Compare each matching command after
cleanup with the same authority, output mode and timing boundaries.
Exact timings depend on the installation, transport, workload and
machine load. Successful service-manager mutations require an
independent login service. Interactive enrollment requires an isolated
credential store and an approval exchange. Provider-dependent Member
operations require a disposable eligible agent. The coverage matrix
also marks unmeasured recovery and confirmation paths explicitly.
Repeating these cases requires those inputs and the same sample count.

Pilot attempts are retained separately. A wait cursor supplied as
`--after=0` was refused by this binary for the selected explicit
filter. The accepted invocation omits that cursor. The Formation
rename pilot omitted the mandatory Command ID. The supplement
repeated rename with unique IDs. A supplement pilot also hit test
enrollment capacity after repeatedly registering Workers; the
accepted run seeds a credential in test storage before timing
revocation. TLS setup rejected too-short synthetic bearers and then
hit enrollment capacity on the fourth registration in a fresh
fixture. The accepted run uses longer synthetic credentials and
seeds the additional Client outside the timed revocation.

The [evidence checksum manifest](fixtures/command-latency-baseline/evidence/SHA256SUMS)
covers all published timing files and the help inventory. All
disposable database containers were removed after the runs.
