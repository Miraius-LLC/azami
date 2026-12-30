+++
date = "2026-12-24"
topic = "cli"
trial_kind = "latency"
title = "Baseline installed CLI command latency"
status = "On hold"
reason = "The isolated representative forms passed. One of three everyday HTTPS rechecks missed the warm p95 target."
revisit_when = "After the next rollout, repeat the same eleven HTTPS forms under matching conditions. Keep unmeasured interactive and service-manager routes separate."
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

The [coverage matrix](../fixtures/command-latency-baseline/coverage.tsv)
maps each of the 63 public or explicitly advertised leaves to a runtime
case or a reason for its gap. All 63 detailed-help cases returned
success, 21 times per case. There are 47 leaves with a successful
or ready runtime observation, four with only a refusal recorded,
and 12 with help only. See [the fixture guide](../fixtures/command-latency-baseline/README.md)
for the raw data, per-command summaries, and reproduction commands.
Warm range and the medians of both ten-sample halves describe
within-run variability. A/A across independent deployments is unmeasured.

### Live Member seat

The [December 16 census](all-commands-census.md#results) ran on
loopback HTTP against an isolated PostgreSQL 19 Ledger starting with
11,800 Events and three connected Worker streams. Its base cohort
used 12 warm samples per command. These columns put the historical
median, new API connections and requests beside today's measurements.
Historical requests include RPCs and, where applicable, direct HTTP.
The current live reads use HTTPS with a different Ledger, load and
revision. Treat the latency comparison as descriptive. An em dash
indicates no measured counterpart. Some rows explicitly identify a
different successful authority or outcome.

| Command | First (ms) | Warm n | p50 / p95 (ms) | Warm range (ms) | Exit | Dec 16 p50 ms / connections / RPCs | Current connections / RPCs |
| --- | ---: | ---: | ---: | ---: | ---: | --- | --- |
| Root help | 5.833 | 20 | 6.569 / 7.681 | 5.673–7.908 | 0 | — | — |
| Version | 5.252 | 20 | 5.634 / 6.862 | 5.031–7.473 | 0 | 8.5 / 0 / 0 | 0 / 0, local |
| Team show | 23.446 | 20 | 22.299 / 138.773 | 17.776–230.986 | 0 | 78.1 / 1 / 2 | 1 / 2 |
| Team list, Member refusal | 45.819 | 20 | 23.953 / 136.004 | 18.487–231.134 | 6 | 121.6 / 3 / 7, success | 1 / 2 |
| Member show | 132.645 | 20 | 17.915 / 124.960 | 15.518–129.738 | 0 | 92.4 / 1 / 2 | 1 / 2 |
| Member list | 16.428 | 20 | 19.472 / 129.706 | 16.735–129.758 | 0 | 128.8 / 3 / 7 | 1 / 2 |
| Pane list | 16.168 | 20 | 15.777 / 123.240 | 15.120–124.184 | 0 | 123.3 / 3 / 7 | 1 / 2 |
| Task list | 16.883 | 20 | 17.501 / 235.333 | 15.079–237.356 | 0 | 67.0 / 1 / 2 | 1 / 2 |
| Task read | 22.922 | 20 | 22.838 / 126.462 | 19.995–240.139 | 0 | 87.7 / 1 / 2 | 1 / 2 |
| **†** Task wait, existing Result | 150.918 | 20 | 143.726 / 560.403 | 30.867–592.070 | 0 | 107.0 / 1 / 4 | 1 / 4 |
| **†** Task wait, deliberate 1 s timeout | 1,009.281 | 20 | 1,009.380 / 1,013.662 | 1,008.099–1,014.492 | 7 | — | 1 / 4 completed, then canceled wait |
| **†** Message read, latest inbox item | 180.073 | 20 | 134.198 / 503.505 | 22.466–611.507 | 0 | 89.9 / 3 / 6 | 1 / 2 |
| Message read, one ID | 23.182 | 20 | 149.076 / 494.898 | 22.825–568.127 | 0 | 88.7 / 3 / 6 | 1 / 2 |
| Message history | 20.903 | 20 | 18.468 / 133.357 | 16.159–134.246 | 0 | — | 1 / 2 |
| Sent Message list | 122.773 | 20 | 17.503 / 128.758 | 15.512–129.365 | 0 | — | 1 / 2 |
| **†** Worker status | 302.067 | 20 | 490.585 / 765.514 | 185.005–812.090 | 0 | — | 0 / 0 |

**†** marks an improvement candidate with warm p50 or p95 of at least 500 ms.
The flag applies to the measured case. An unmeasured route has no threshold verdict.

The read results show substantial variation between calls, including
successes above 120 ms in several command families. This series
measures whole process time. It cannot apportion those tails to
local context, HTTPS, Server work or release-profile scheduling.
The Member team's directory authorization returned
`team_actor_required`; the separately isolated Operator rows cover
the successful command. The wait rows distinguish an already recorded
Result and a deliberately pending Task with a one-second CLI deadline.
That timeout is an input, not a tail percentile for successful wait.

#### Everyday HTTPS recheck

The 35 representative isolated forms [passed on 2026-12-28](everyday-remote-latency.md). On 2026-12-29, 11 everyday HTTPS forms ran on macOS arm64 from 13:24 to 13:25 JST with Server `4cde0b3f6` and CLI and Worker `2a69f579c`. Each form ran sequentially, with 20 samples after a discarded first call and no failures. The client load average was 7.5–11.6 and the Server host load average was 25.2. The p50 range was 38–137 ms. Six p95 values exceeded 500 ms: `member show` 522, `team show` 511, `task list` 839, `task list --all` 679, `message read --history` 758, and `team list` 835. The other forms were `member list`, `message list`, `message read`, `node show`, and `pane list`. Repeat these 11 after the next rollout with matching conditions. The targets remain warm median and p95 below 500 ms, with a measured cause and decision for p95 at or above 100 ms.

##### December 30 rollout recheck

All three cohorts used development build `0928495f2` for the Server,
Worker and CLI, the same 11 commands in order, and 20 warm samples
after one discarded call per command. All 660 warm calls succeeded.

| Run (JST) | Client load (start → end) | Client uptime (start → end) | Warm p50 range (ms) | Warm p95 range (ms) | Forms outside target |
| --- | --- | --- | ---: | ---: | ---: |
| 10:17:59–10:18:21 | 21.22 → 21.93 | 2d 20h 46m → 2d 20h 46m | 47–105 | 58–235 | 0 |
| 11:06:32–11:07:07 | 18.68 → 13.23 | 2d 21h 34m → 2d 21h 35m | 45–207 | 51–572 | 1 |
| 12:30:08–12:30:28 | 5.48 → 5.92 | 2d 22h 58m → 2d 22h 58m | 38–134 | 47–413 | 0 |

No heavyweight check was running at the start or end of the second
and third runs. The first run has no check-state record. A separate
client at 10:21 had p95 26–70 ms, maximum 82.4 ms and zero failures.
Server host load was about 4–5 on December 30, below the 25.2
recorded on December 29. The build and load changed together.

| Form | Run 1 p50 / p95 / max (ms) | Run 2 p50 / p95 / max (ms) | Run 3 p50 / p95 / max (ms) |
| --- | ---: | ---: | ---: |
| `member show` | 68 / 196 / 333 | 207 / 572 / 627 | 52 / 199 / 385 |
| `member list` | 79 / 166 / 187 | 76 / 219 / 344 | 64 / 91 / 95 |
| `team show` | 84 / 204 / 310 | 82 / 362 / 444 | 68 / 161 / 191 |
| `team list` | 105 / 235 / 316 | 140 / 366 / 400 | 134 / 413 / 749 |
| `task list` | 76 / 196 / 204 | 81 / 461 / 607 | 57 / 311 / 332 |
| `task list --all` | 71 / 193 / 225 | 110 / 319 / 584 | 73 / 92 / 105 |
| `message list` | 66 / 180 / 193 | 106 / 320 / 323 | 63 / 104 / 201 |
| `message read` | 73 / 184 / 185 | 57 / 106 / 210 | 53 / 176 / 393 |
| `message read --history` | 64 / 166 / 185 | 75 / 208 / 225 | 57 / 160 / 418 |
| `node show` | 47 / 58 / 64 | 45 / 51 / 55 | 38 / 47 / 59 |
| `pane list` | 62 / 170 / 187 | 63 / 182 / 314 | 61 / 219 / 313 |

In the second run, `member show` took 572.3 and 627.1 ms on warm calls
5 and 12. Calls 12–15 formed the longest slow group, spanning 353.8–627.1
ms. The separately discarded first call took 5,585.7 ms. The other
first calls in that run were 48.5–273.4 ms, and the first run's
`member show` started at 62.6 ms. A separate Member-seat pair after a
roughly five-minute pause took 100.2 and 84.4 ms.

For the 5.586-second first call, the OS log shows both DNS queries
finished within 10 ms. The connection to the Server began at
11:06:32.761 JST, and certificate verification started at 11:06:32.766.
The remaining delay occurred after connection start. The log does not
distinguish a TLS handshake delay from an HTTPS response delay. The
cause is unknown.

Separate diagnostic runs sampled CLI socket timing without recording
payloads. The 10:22 diagnostic used a Member seat at load 20.77.
Each row is the invocation at the warm wall-clock p95 for that form
in this diagnostic, with all times in ms. Startup spans process launch
through observer initialization. Local IPC includes caller and seat
checks. The TLS column estimates the initial encrypted exchange.
HTTPS wait includes network, Server processing and client scheduling.
The residual includes uninstrumented work and waiting. The Server
processing time was unavailable separately.

| Form | Wall | Startup | Local IPC | DNS + TCP + TLS | HTTPS wait | Residual |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `member show` | 126.1 | 15.7 | 64.3 | 22.6 | 11.6 | 12.0 |
| `member list` | 124.3 | 14.8 | 63.8 | 10.1 | 15.5 | 20.0 |
| `team show` | 104.1 | 8.9 | 43.2 | 17.0 | 19.0 | 16.1 |
| `task list` | 122.6 | 17.0 | 61.3 | 20.7 | 9.2 | 14.3 |
| `task list --all` | 210.3 | 8.1 | 148.5 | 22.3 | 7.2 | 24.2 |
| `message list` | 91.3 | 6.8 | 41.5 | 10.3 | 21.6 | 11.1 |
| `message read` | 91.9 | 8.3 | 40.8 | 22.7 | 14.1 | 6.1 |
| `message read --history` | 103.8 | 11.3 | 37.6 | 11.4 | 11.4 | 32.1 |
| `node show` | 58.8 | 6.5 | 11.2 | 0.0 | 0.0 | 41.1 |
| `pane list` | 100.7 | 7.6 | 62.2 | 17.1 | 4.5 | 14.9 |

The Member seat lacked authority for `team list`. Its 20 warm
refusals were excluded and the command was measured from the
coordinator seat. At client load 20.77 and then 5.47–5.28, `member show` local
IPC medians were 43.7 and 42.5 ms, respectively, and local p95 values
were 60.2 and 79.8 ms. The two local binding checks have a cost even
in the quieter run. For the coordinator's `team list` at load 43.71,
local IPC p50/p95 was 32.8/145.3 ms, and HTTPS reply wait was
48.0/57.1 ms. `node show` made
no Server connection and was 58 ms p95 in the first normal cohort.

At 11:10 JST, four `member show` calls took 340–400 ms, with
284–319 ms in local IPC. Simultaneous direct snapshots took 2.0–12.1 ms,
lifecycle subscriptions 2.9–15.3 ms, foreground lookups 0.6–1.2 ms,
and a `ps` PID listing 41–59 ms. Other rounds did see snapshot or
subscription calls around 112–114 ms. In the sampled Worker thread,
138 of the 152 stack samples under window reconciliation were in
`foreground_conversation` enumerating all processes through
`sysinfo`. A separate ID-only kernel enumeration of approximately 1,397
processes had p95 0.037 ms. The stopped-job check still needs current
evidence for processes on the same terminal.

All 30 commands in that diagnostic made two Worker binding lookups,
one before the Server's preparation response and one after it. On the
generic Codex path, each lookup checks one pane and enumerates PIDs once.
Qualified Claude and dedicated Codex paths can skip that enumeration.
Periodic observation runs separately and shares one list within a
multi-pane sweep. The socket and stack traces could not count periodic
scans or event-driven retries during individual commands.

A [separate trial](../../worker/macos-pid-enumeration.md) measured whole
PID enumeration at 14.46 ms median and 16.07 ms p95, or 20.22–22.76 ms
p95 with two fresh enumerations running concurrently. Applying those
values to two lookups suggests 29–32 ms of enumeration, or about
40–46 ms if both overlap another scan. This leaves roughly 240–290 ms
unattributed. The timing estimate does not identify the cause of the
second run's untraced outliers. Keep both binding checks and consider
PID-only enumeration separately.

**Decision: On hold.** The second run missed the warm p95 target
for `member show`. The third run met both percentile targets, with
`team list` reaching 413 ms p95 and 749 ms maximum. The phase samples
establish local verification costs for `member show` and `team list`.
They leave several slow samples and the precise causes of the other
forms at or above 100 ms unresolved. Keep `node show` as the local
control and retain the existing verification until a specific avoidable
cost is measured. Repeat all 11 forms after the next rollout.

The [timing samples](everyday-https-recheck-2026-12-30.tsv) include the
discarded first calls (`i = 0`). Original timing TSV SHA-256, in run order:

- `6643c5dc89b2302df60353c07bc6d5a0c59a2ce95c6f56053910c1350430cf06`
- `febbdf5e7f06e8dd96d9284911ea4ac60e86cf8940afe0bbc2560476b6525f36`
- `b0625afefd15b7f679db52a07866a5af43ee73fb463bb7915431e2dd1d97efcf`

### Selected isolated successful writes

Each cell below is the warm median / p95 in ms, 20 observations per
backend. First observations, min–max and all other cases are in the
evidence summaries.

| Operation | SQLite | PostgreSQL 19 | Dec 16 p50 ms / connections / RPCs | Current connections / RPCs |
| --- | ---: | ---: | --- | --- |
| **‡** Member add | 17.733 / 27.131 | 67.253 / 135.972 | 216.0 / 4 / 9 | 4 / 9, PG |
| **‡** Member move | 15.746 / 22.953 | 58.064 / 229.679 | 199.9 / 4 / 9 | 4 / 9, PG |
| **‡** Member delete | 15.850 / 22.469 | 56.435 / 132.837 | 194.4 / 4–5 / 9 | 4 / 9, PG |
| Task create | 10.459 / 14.409 | 24.416 / 101.464 | 68.7 / 1 / 2 | 1 / 2, PG |
| Task write, Progress | 9.258 / 16.294 | 23.777 / 120.754 | 67.0 / 1 / 2 | 1 / 2, PG |
| Task write, Result | 10.150 / 16.991 | 25.114 / 98.273 | — | — |
| Task close | 9.368 / 21.502 | 23.784 / 59.078 | 146.3 / 3 / 7 | 1 / 2, SQLite |
| Task cancel | 9.688 / 24.287 | 25.546 / 66.126 | 142.1 / 3 / 7 | 1 / 2, SQLite |
| Message write to Member | 10.595 / 25.867 | 34.981 / 80.318 | 123.6 / 4 / 7 | 1 / 2, SQLite |
| Team create | 10.121 / 19.963 | 32.692 / 65.770 | 13.2 / 2 / 4 | — |
| Team rename | 9.435 / 11.424 | 17.554 / 25.145 | 144.4 / 3 / 7 | 1 / 2, seated SQLite |
| **†** Team close, no subscription | 5,014.677 / 5,021.233 | 5,043.686 / 5,109.525 | 11.8 / 1 / 2, historical Operator path | 1 / 2 |
| Team close, subscribed window and receipt | 116.727 / 118.530 | 160.719 / 211.420 | — | 1 / 2 |
| Server check-ready | 9.088 / 12.608 | 9.930 / 15.081 | 10.0 / 1 / 1 HTTP | — |
| Worker recover | 15.196 / 21.825 | 20.626 / 29.424 | 16.6 / 1 / 1 HTTP | — |
| Worker revoke | 9.217 / 11.070 | 15.516 / 19.256 | 11.2 / 1 / 1 HTTP | — |
| Server start to Ready | 18.650 / 18.931 | 39.016 / 42.267 | — | — |
| Worker start to authenticated Node marker | 32.584 / 33.094 | 33.661 / 34.727 | — | — |

**‡** marks a seating follow-up. These commands kept the historical
four-connection, nine-RPC shape. Their historical maxima were 758.7 ms
for add, 1,618.3 ms for move and 1,944.9 ms for delete. Their current
fresh-ledger p95 values are under 500 ms.

| Other December 16 form | Dec 16 p50 ms / connections / RPCs | Current baseline coverage |
| --- | --- | --- |
| Message write, command status | 103.4 / 3 / 6 | Status lookup form unmeasured |
| Worker pairing | 45.0 / 1 / 1 | Legacy pairing form outside the current inventory |
| Worker join | 21.7 / 1 / 2 | Interactive enrollment unmeasured |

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
| [Long-history live reads](../../storage/live-read-latency.md#results) | Team show 481 / 737 ms and Task list 464 / 588 ms in the instrumented live cohort. | 22.30 / 138.77 and 17.50 / 235.33 ms on this live seat. | Median and p95 are lower. Team cardinality, load and build differ. |
| [Committed history reuse](../../storage/committed-history-reads.md) | Warm Event decode counts fell from 75,414 to 0 for Team show, 75,408 to 0 for Task list and 150,828 to 0 for Task read. | The matching current p50 values are 22.30, 17.50 and 22.84 ms. | Low medians are consistent with less replay. Decode counts were unmeasured on the deployed Server. |
| [Seated lists](../team/seated-list-entry.md#results) and [Task completion](../task/seated-task-completion-entry.md) | 3 connections / 7 RPCs became 1 / 2 on their fixtures. The [older census](all-commands-census.md#results) measured PG task close at 146.3 / 337.1 ms for its base condition. | Task close on fresh PG 23.78 / 59.08 ms; live Member and Task list 19.47 and 17.50 ms p50. | Shorter wall time in the fresh fixture. Counts and older long-history workload were unmeasured on this revision. |
| [TCP_NODELAY](tcp-nodelay-routine-reads.md#results) | Loopback Member list 51.21 → 10.42 ms, Member show 92.66 → 11.09 ms, Task list 51.42 → 10.60 ms at p50. | Deployed HTTPS 19.47, 17.92 and 17.50 ms p50. p95 is 124.96–235.33 ms across the three cases. | The old median gap is absent in these medians. The cause of the current tails remains unmeasured. |
| [Held Task wait](../task/held-task-wait-qualification.md#results) | 34.2 → 31.3 ms median in its report-arrival check; that comparison starts after the waiter opens. | 143.73 / 560.40 ms from process launch to receipt of an already recorded Result. | **Follow up.** The current path has a measurable tail. The report-arrival boundary differs. |
| No-subscription Team close, R27 record in `67a60262b:docs/experiments/server/team-close-notice-wait.md` | R27 experiment 5,036.09 / 5,046.38 → 30.45 / 46.18 ms. Its candidate was on the separate review branch. | 5,014.68 / 5,021.23 ms on SQLite and 5,043.69 / 5,109.53 ms on PG without a subscription. Subscribed with receipt, 116.73 / 118.53 and 160.72 / 211.42 ms. | The current policy retains the no-subscription upper bound. The old experiment used two seats, while these cohorts use one auxiliary seat. |
| [First Message wake](../../server/fixed-wait-survey.md#first-message-through-the-worker) | Provider input 929.5 → 51.5 ms in the wake trial. | CLI write 10.60 / 25.87 ms on SQLite and 34.98 / 80.32 ms on PG. | Provider input and Receipt arrival were unmeasured. CLI return measures a different boundary. |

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

The [evidence checksum manifest](../fixtures/command-latency-baseline/evidence/SHA256SUMS)
covers all published timing files and the help inventory. All
disposable database containers were removed after the runs.

## Existing-Result wait phase diagnosis

Use the same live Member seat, reported Task, language, JSON and
one-second command budget as the baseline. Alternate the installed
binary and a release build from `8fbcc3d6` with client-side timing
marks. Take one first pair and twenty subsequent pairs. Preserve
all statuses and require byte-identical successful responses for
the phase comparison. Record process launch to wait preparation,
new connection setup, RPC spans, local observation and client idle
sleep. Separate the report match and body read. The Server's response
provides the held flag. The fixture only reads the existing Result.

The paired run used the same host with one-minute loads of 32.39
before and 30.84 afterward. The diagnostic executable SHA-256 was
`064419794fa244dea5d5dc3c8bd42357cd468ccc02d2993f63e23edad524a71a`.
All 21 pairs matched byte for byte and exited zero. The first
installed / diagnostic observation was 378.18 / 240.84 ms. The
warm distributions below each contain 20 samples. The previous
baseline's 560 ms p95 did not recur. The installed and diagnostic
series also have different spreads within this run, so these values
do not estimate a speed impact from the probe.

| Elapsed interval | p50 (ms) | p95 (ms) | Range (ms) |
| --- | ---: | ---: | ---: |
| Installed CLI control, whole process | 200.05 | 270.15 | 22.21–354.22 |
| Diagnostic CLI, whole process | 135.16 | 349.96 | 25.12–466.18 |
| Launch through entry to wait preparation | 5.18 | 6.21 | 4.31–6.41 |
| HTTPS connector setup | 6.29 | 25.10 | 5.53–27.81 |
| Combined RPC intervals outside connector setup | 8.69 | 32.27 | 6.66–36.08 |
| Other intervals outside startup and RPC | 115.42 | 327.40 | 6.12–426.68 |
| Within the other intervals, local seat/terminal verification | 111.83 | 325.62 | 4.30–424.65 |

Connector time is the union of connection spans, including TCP and
TLS. RPC intervals run from submitting the HTTP call to response
body release, so their times include network and Server work. The
summary removes the overlapping connector interval and uses the
remaining elapsed time as the residual. Whole-process timing uses a
monotonic clock, and probe intervals use a common wall clock on the
same host. Percentiles of these per-sample partitions need not sum.

All 21 diagnostic invocations opened one connection, performed one
Prepare and three Execute RPCs, and matched in the first report
batch. The Execute after match retrieves the body. The scan Execute
RPC itself was 1.71 ms median, 2.72 ms p95 and at most 20.81 ms in
the warm run. The largest total, 466.18 ms, included 424.65 ms across
the four local verification calls. Local verification exceeded
100 ms in 14 of 20 warm samples. One or more of the four checks can
take over 100 ms, in preparation, before matching, or before reading
the matched body. The probe times the local verification function
as a whole and leaves the source of the delay within that function
unresolved.

The Client requested a hold budget for the report batch. The reply's
held bit indicates that the Server acquired a hold slot. In the
[current Server reader](../../../../apps/server/src/workers/formation_entry/read.rs)
the initial nonempty snapshot can return through that path immediately.
No client idle-sleep marker appeared and the first batch already
contained the Result. The long invocations spent their additional
time outside the report RPC, primarily in local verification.

See the [paired trace](../fixtures/command-latency-baseline/evidence/wait-phase.raw),
[phase summary](../fixtures/command-latency-baseline/evidence/wait-phase.tsv)
and [rerun instructions](../fixtures/command-latency-baseline/README.md#repeat-the-existing-result-wait-trace).
The diagnosis touches no application or Server behavior on the
published experiment branch.

## What runs inside Member seat verification

The diagnostic CLI uses the installed revision above. The three reads
use the everyday Server from one Herdr pane. Member Message write uses the
SQLite loopback fixture with simulated Herdr and an enrolled Worker.
The Message timings only characterize that fixture. It executes the same
successful CLI Prepare and Submit path without writing to the everyday
Ledger. Each form completed 21 invocations. The table excludes the first
invocation from timings. Counts held for all 21 invocations, including
the first.

| Command | CLI member binding checks | Configuration captures and owned relay probes | Herdr `events.subscribe` plus `session.snapshot` | Binding checks total, warm p50 / p95 |
| --- | ---: | ---: | --- | ---: |
| Task wait, existing Result | 4 | 2 | 4 + 4 | 224.227 / 439.304 ms |
| Team show, one Team | 2 | 1 | 2 + 2 | 109.717 / 212.434 ms |
| Task list, one Team | 2 | 1 | 2 + 2 | 56.795 / 223.416 ms |
| Message write to one Member, isolated | 2 | 1 | 2 + 2 | 0.338 / 0.398 ms |

All four commands enter `prepare_entry` in
[Formation entry](../../../../apps/azami/src/formation_entry.rs).
Its first check supplies the live pane and session to Prepare. The
second compares the current binding against the one Prepare used,
before issuing Execute or Submit. On an existing-Result Task wait,
the two later checks occur before the batch Execute that finds the
Result and before the Execute that fetches the report body. Those
checks compare against the reader's original binding in
[`run_task_wait`](../../../../apps/azami/src/main.rs). The measured
warm p50 / p95 by position was 53.568 / 221.292 ms, 53.506 /
127.237 ms, 1.598 / 227.242 ms and 2.060 / 111.621 ms. Per-position
percentiles cannot be added to reproduce the invocation percentile.
Recovery or repeated wait batches can add checks.

On the observed route, the local CLI enters the in-process
[qualified host](../../../../apps/worker/src/claude/qualified/mod.rs),
which calls [Herdr's pane lookup](../../../../plugins/herdr/src/worker.rs).
Each lookup opens a lifecycle subscription, waits for its
acknowledgment, opens a separate connection for `session.snapshot`,
reads and decodes the full snapshot under continuity checking, then
selects the caller's pane. `snapshot` includes connection, response and
decoding time. The qualified Claude branch returned before process or
native socket qualification on every sample. The probe saw zero
`pane.process_info` requests and zero local native-Codex caller lookups.
The two measured Herdr spans together accounted for 99.7% of the total
Task wait verification time across invocations. Their warm per-invocation
p50 / p95 was 112.023 / 220.761 ms for lifecycle subscription and
114.117 / 237.434 ms for reading the stable snapshot. The earlier
phase profile above had a different latency distribution. The
absolute durations describe this series and do not isolate scheduling
inside the Herdr process.

Configuration capture also tests the local owned relay with
`Hello::Caller`. None of these commands selected that route in this
series. Task wait captures configuration once for Prepare and again
before using the prepared reader. The two relay probes combined took
0.318 ms at p50 and 65.848 ms at p95. The span is client-side and
does not identify how much time the Worker itself spent walking peer
ancestry. The source for an owned match checks kernel peer identity,
provider ancestry, foreground and the current launch before issuing
the binding. That path and its costs are outside this series. Server
Prepare and Execute are separate network calls outside the local
binding spans.

Immutable configuration and the pinned binding can be shared within
the invocation. Passing the first configuration into the prepared
Task wait reader is a way to remove the second discovery attempt
while keeping every live verification. Reusing one lifecycle
subscription for the command is a candidate for removing repeated
Herdr subscription handshakes. Each verification boundary would
still require a fresh stable snapshot and the same qualification
against origin, pane, session and owned generation. A gap, invalidated
snapshot or changed authority needs the existing failure and
reacquisition handling. A single observation cached through all
RPCs cannot establish that the window still has the same conversation
after an intervening RPC or wait. Herdr's snapshot and event stream
currently have no common sequence. Reusing one snapshot for several
boundaries would require stronger provider evidence of continuity,
including conversation replacement within a pane. No product change
was made in this trial.

The first live series stopped at Task wait invocation 6 with exit 7
(`task_wait_timeout`). It used the same one-second timeout during a
build. This overlap does not establish causality. The remaining live
series recorded every exit status and completed 63 of 63 calls
without changing the timeout. The first isolated fixture attempt
failed its instrumentation assertion because the test launcher clears
the environment. The fixture now explicitly passes the probe switch
to the CLI. The isolated SQLite test completed 21 successful Messages.

See the [live trace](../fixtures/command-latency-baseline/evidence/seat-live.tsv),
[exit statuses](../fixtures/command-latency-baseline/evidence/seat-live-status.tsv),
[isolated Message trace](../fixtures/command-latency-baseline/evidence/seat-message.tsv),
[stopped live trace](../fixtures/command-latency-baseline/evidence/pilot-seat-live.tsv),
and [reproduction steps](../fixtures/command-latency-baseline/README.md#member-binding-profile).

## Recheck against earlier latency improvements

The following compares the original evidence with the installed
revision's measurements and code. **Retained in counts** identifies
the same measured traffic shape. **Retained in code** identifies an
existing optimization whose original latency effect was not remeasured.
**Open** identifies an unmatched path or measurement. The elapsed
times use the boundary named in each record.

| Prior record | Then | Now on `8fbcc3d6` | Assessment |
| --- | --- | --- | --- |
| [Seated lists](../team/seated-list-entry.md#results) | Team, Member and Pane lists each went from 3 connections / 7 RPCs to 1 / 2. Local p50 was 15.310 → 10.670, 15.548 → 10.110 and 16.030 → 12.414 ms, respectively. | Live Member and Pane list p50 was 19.472 and 15.777 ms. Live Member and Pane lists and an isolated Coordinator Team list each used 1 / 2. | **Retained in counts.** The live non-Coordinator Team list returned exit 6 after the same RPC pair. The successful Team list was isolated. |
| [Seated Task completion](../task/seated-task-completion-entry.md#results) | Close and cancel each went from 3 / 7 to 1 / 2 on SQLite and PostgreSQL. | The earlier current-baseline p50 for close and cancel was 9.368 and 9.688 ms on SQLite and 23.784 and 25.546 ms on PostgreSQL. Both used 1 / 2 in the current SQLite trace. | **Retained in counts on SQLite.** Current PostgreSQL was timed in the baseline but not traced. |
| [Seated Team mutation](../team/seated-team-mutation-entry.md#results) | Rename and close each went from 3 / 7 to 1 / 2 on both databases. | Both used 1 / 2 in the current seated SQLite trace. The earlier 5,014.677 ms SQLite Team close median used Operator authority with no Worker subscription. | **Retained in counts on SQLite.** Current PostgreSQL mutation counts were not traced. |
| [CLI runtime startup](cli-runtime-startup.md#apple-silicon-first-output-profile) | macOS first-output p50 / p95 was 3.817 / 4.156 ms for help and 3.793 / 4.185 ms for version. One Tokio worker previously reduced config/status instructions by 5.45% / 5.67% in paired Linux tests. | Whole-process p50 / p95 was 6.569 / 7.681 ms for root help and 5.634 / 6.862 ms for version. Launch to entry into wait preparation was 5.18 / 6.21 ms. Early presentation return and the one-worker short-command runtime are present. | **Retained in code.** The first-output and process-exit boundaries, workloads and host load differ. |
| [Shared Fluent presentation catalog](cli-presentation-startup.md#results) | Linux debug Japanese version used 6,952,387 → 7,226,310.5 median instructions (+3.94%, inside the 5% tolerance), p50 12.153 → 11.836 ms. | The per-language `OnceLock` is still present. The current arm64 release version p50 is 5.634 ms. | **Retained in code.** Debug Japanese instruction cost and release wall time measure different things. |
| [TCP_NODELAY](tcp-nodelay-routine-reads.md#deployed-cli-comparison) | Deployed HTTPS p50 before → after was 180 → 29 ms (Member list), 85 → 42 (Member show), 117 → 34 (Task list), 122 → 29 (sent Message list). | The same command forms gave p50 19.472, 17.915, 17.501 and 17.503 ms. The client connector still enables the option. | **Retained in code.** The median signature is consistent with the improvement. The old/new crossover was not repeated. Current tails can grow before HTTPS starts. |
| [Claude session-start pane read](../../herdr/pane-creation-notice-gap.md#claude-session-start-signals) | Targeted `pane.get` following a startup hint reduced report-to-observation p50 from 4,937.405 to 73.454 ms. | The bounded startup path still calls `pane.get`. Ordinary wait verification instead made four `events.subscribe` and four `session.snapshot` calls. Binding-check p50 was 224.227 ms in that series. | **Retained in code for startup.** The authorization path is a candidate for the same scope reduction. Its timings are distinct from startup publication. |
| [Unchanged Worker Snapshot admission](../../server/worker-observation-admission.md#decision) | Wait p95 13.031 → 3.803 ms and 14.098 → 4.569 ms by bypassing the seated-window read on unchanged layouts. | The Server still checks possible window loss from the current-generation projection before reading seated window IDs. The CLI opened a fresh lifecycle subscription at every binding check. | **Retained in code on the Server.** The admission p95 was not remeasured. The Server fast path starts from a newly received Snapshot with known generation. |
| [Shared current-seat comparison](../../decisions/share-current-seat-comparison.md) | Deferred. No latency result. Revisit a pure predicate with distinct authorization and replay tests on SQLite and PostgreSQL. | The CLI pins origin, pane, session and launch generation. Its current repeated cost is acquiring evidence, not comparing the fields. No predicate change was benchmarked. | **On hold.** Keep separate enforcement, including the transaction-time binding/session check, Role lookup and rejection order. |

The RPC counts start at the outgoing client transport. Local Herdr
connections have a separate boundary. Task wait kept one HTTPS
connection and performed one Prepare and three Executes in all 21
successful traces. Prepare opens the reader, and the Executes
open the wait, match a Result and retrieve its body. The old remote
seat discovery and credential exchange were not observed in those
traces. The repeated work is four local reads of Herdr evidence.

The startup improvement provides an existing `pane.get` request
path. A narrow authorization read is worth measuring if it returns
the same target and current session facts, preserves window identity
and the existing native process and provider checks, and keeps the
lifecycle invalidation check. A narrower payload by itself does not
remove the subscription round trip. Loss of continuity or insufficient
single-pane evidence still requires the full qualified read or refusal.
Do not extrapolate the startup savings to this case.

The Server's unchanged-Snapshot shortcut skips a storage read using
fresh evidence it has already received. A CLI equivalent can first
reuse the subscription while separately acquiring fresh evidence at
each existing authorization boundary. Skipping a fresh read would
require a current provider revision that covers same-pane conversation
and foreground changes, a way to verify that revision across each
boundary, and fail-closed handling of gaps. A previous snapshot or the
absence of a notification does not provide that proof.

The [current transport count trace](../fixtures/command-latency-baseline/evidence/formation-transport.tsv)
contains 15 successful live reads, three expected live Team list
refusals, and 18 successful calls across three fresh SQLite fixture
runs. All 36 reached the same one-connection, two-RPC shape. The
isolated Message writes and live Team show, Task list and sent Message
list also used that shape. The first runner attempt stopped on the
system awk's reserved `index` name before collecting a count. The
[next pilot](../fixtures/command-latency-baseline/evidence/pilot-formation-transport.tsv)
passed an unsupported Team filter to Team list and reached an invalid
Team rename missing its required command ID. The successful series
fixed both arguments and kept product code, parameters of the other
commands and protocol timing unchanged.

## Cases at or above 500 ms

The threshold applies when either the warm median or p95 in the
[original summary](../fixtures/command-latency-baseline/evidence/summary.tsv)
is at least 500 ms. It flags 3 of 63 commands, or 5 case and backend
rows. The supplementary Message read adds one more command and one
case at that threshold. The [full coverage table](../fixtures/command-latency-baseline/coverage.tsv)
marks the command families. The table retains diagnostic rows whose
baseline p50 or p95 reached 100 ms. Only rows marked **†** meet the
500 ms threshold. Commands without a measured runtime result remain
unclassified.

Each row below is the slowest comparable diagnostic invocation with
the original exit status. The live reads have ten traces each across
two serial passes, the deliberate timeout has five traced executions,
and the existing-Result wait reuses its 21 paired observations.
The isolated write and closure cohorts have five traces each, including
the first invocation. These diagnostic maxima attribute individual
calls. The baseline median and p95 remain the decision threshold.

Startup ends at entry to main. Connect is the outbound Server TCP/TLS
connector time. RPC is completed request time with connect and the
measured closure wait removed. Local is fresh Member verification or,
for Worker status, the traced local service and adapter probes. Wait
is the incomplete held RPC cut off by an explicit Task wait deadline,
or the Server's notice push and receipt wait inside Team close. Other
is elapsed time outside those probes. Figures are milliseconds.

| Case | Baseline p50 / p95 | Trace wall | Startup | Connect | RPC | Local | Wait | Other |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `member-list` | 19.47 / 129.71 | 132.04 | 3.94 | 7.03 | 4.76 | 113.81 | 0.00 | 2.51 |
| `member-show` | 17.91 / 124.96 | 126.78 | 4.94 | 7.25 | 4.93 | 106.60 | 0.00 | 3.06 |
| `message-list` | 17.50 / 128.76 | 156.30 | 7.25 | 26.01 | 7.79 | 111.03 | 0.00 | 4.23 |
| `message-read` | 18.47 / 133.36 | 466.77 | 7.91 | 130.41 | 99.25 | 222.20 | 0.00 | 7.00 |
| `pane-list` | 15.78 / 123.24 | 128.43 | 3.76 | 5.95 | 3.79 | 112.42 | 0.00 | 2.52 |
| `task-list` | 17.50 / 235.33 | 232.84 | 3.63 | 6.77 | 5.36 | 214.64 | 0.00 | 2.44 |
| `task-read` | 22.84 / 126.46 | 240.10 | 4.40 | 6.09 | 7.98 | 218.40 | 0.00 | 3.24 |
| **†** `task-wait-existing` | 143.73 / 560.40 | 466.18 | 3.95 | 25.10 | 9.51 | 424.65 | 0.00 | 2.98 |
| **†** `task-wait-timeout` | 1009.38 / 1013.66 | 1007.90 | 4.54 | 6.60 | 6.55 | 109.32 | 878.02 | 2.87 |
| `team-list` | 23.95 / 136.00 | 317.12 | 5.01 | 71.72 | 17.45 | 216.59 | 0.00 | 6.34 |
| `team-show` | 22.30 / 138.77 | 428.28 | 10.77 | 58.42 | 106.94 | 222.97 | 0.00 | 29.17 |
| **†** `worker-status` | 490.58 / 765.51 | 1214.31 | 4.80 | 0.00 | 0.00 | 1154.90 | 0.00 | 54.60 |
| **†** `team-close (SQLite)` | 5014.68 / 5021.23 | 5018.02 | 6.25 | 0.15 | 4.38 | 0.00 | 5000.90 | 6.34 |
| `member-add (PG)` | 67.25 / 135.97 | 62.02 | 5.30 | 0.51 | 50.17 | 0.39 | 0.00 | 5.66 |
| `member-delete (PG)` | 56.44 / 132.84 | 45.46 | 5.48 | 0.48 | 33.04 | 0.37 | 0.00 | 6.09 |
| `member-move (PG)` | 58.06 / 229.68 | 58.93 | 6.06 | 0.50 | 45.11 | 0.60 | 0.00 | 6.66 |
| `task-create (PG)` | 24.42 / 101.46 | 21.87 | 5.17 | 0.14 | 11.05 | 0.54 | 0.00 | 4.96 |
| `task-write-progress (PG)` | 23.78 / 120.75 | 23.97 | 5.51 | 0.14 | 6.27 | 0.43 | 0.00 | 11.62 |
| **†** `team-close (PG)` | 5043.69 / 5109.52 | 5054.35 | 4.30 | 0.15 | 42.43 | 0.00 | 5003.68 | 3.78 |
| `team-close-subscribed (SQLite)` | 116.73 / 118.53 | 119.07 | 6.11 | 0.16 | 3.48 | 0.00 | 104.22 | 5.09 |
| `team-close-subscribed (PG)` | 160.72 / 211.42 | 142.63 | 4.11 | 0.14 | 20.18 | 0.00 | 114.38 | 3.83 |
| **†** `message-read-inbox` (supplement) | 134.20 / 503.51 | 611.51 | 5.56 | 98.71 | 265.63 | 117.07 | 0.00 | 124.54 |

- **Task wait with an existing Result.** The baseline p95 was 560.40 ms.
  The slowest paired diagnostic trace was 466.18 ms, including 424.65 ms
  of fresh local verification. The 500 ms tail did not recur in that series.
- **Worker status.** The provider-availability probe accounted for
  1,085.20 ms of the 1,214.31 ms trace. It calls the Herdr adapter's
  `probe` without an expected target, which opens the ordinary
  observation and reads its initial view. The process made zero Server
  RPCs. Registration, service-manager queries, provider executable
  discovery and managed-child IPC were measured separately. The
  probe needs to report adapter availability. A smaller check needs
  to preserve the distinction between an available observation and a
  listening but unusable socket.
- **Waits with a product reason.** The deliberate Task wait timed out
  as requested. In the selected trace its final held request occupied
  878.02 ms until cancellation. This includes in-flight time within
  the wait and preserves the caller's one-second budget. The subscribed
  Team close notice and its maximum five-second wait are retained by
  product decision. The observed notice push and receipt wait took
  104.22 ms on SQLite and 114.38 ms on PostgreSQL. The poll interval in
  the tested Server is 100 ms. This measures the real waiting path with
  a scripted receipt and does not assign the entire measured interval
  to the poll alone.
- **Wait already addressed by R27.** The sampled no-subscription
  runs spent about five seconds in the notice phase. This baseline
  predates the R27 merge candidate `a6ee8c60`, which skips waiting for
  recipients with no eligible subscribing Worker. It preserves
  the path for a subscribed window. The original R27 controlled
  comparison reduced the no-subscription median from 5,036.09 to
  30.45 ms. Retain the pre-R27 flag as the before measurement.

The [selected trace rows](../fixtures/command-latency-baseline/evidence/delay-selected.tsv)
and [reproduction steps](../fixtures/command-latency-baseline/README.md#latency-attribution-traces)
retain the exact counts and subphases. The first live pass did not
instrument cancellation of the outstanding wait RPC. A second pass
added that diagnostic without changing the budget. The initial build
of the standalone runner failed to locate the hyphenated module
filename. It produced no observation. All traced reads used the
existing seat. Every measured write used a disposable Server.

### December 16 fixture cross-check

The historical inbox case runs `message read --team` with no
`--history`; the single-item case passes an immutable Message ID.
The current supplement repeated both forms on the live seat with the
diagnostic build from the pinned CLI revision. Both forms returned the
same already-received Message in all 21 invocations each. The runner
retained elapsed time and allowlisted transport markers. The two forms
each made one connection and two Formation entry RPCs in all samples.
Inbox p95 crossed the threshold by 3.505 ms in this series only. Its
p95 sample spent 338.71 ms in Herdr verification, 123.37 ms in connection
setup and 25.33 ms in completed RPCs. The slowest inbox sample had a
larger RPC interval. One exact-ID sample also exceeded 500 ms, while
its p95 was 494.898 ms. The historical loopback and current live HTTPS
series do not establish a comparable elapsed-time regression.

The [earlier Formation hot-path record](../task/formation-hot-path-latency.md#report-written-to-wait-return-and-body-access)
counted one fresh local observation, with two Herdr socket requests,
for every additional successful poll. The current existing-Result wait has
that same operation before the Execute that scans for a Result. The
current trace counted four pairs because it also checks before and
after Prepare, and again before the Execute that releases the report
body. Each pair is exactly `events.subscribe` plus `session.snapshot`
in the observed route. Reusing the lifecycle subscription would target
the repeated first request. The [Claude startup optimization](../../herdr/pane-creation-notice-gap.md#claude-session-start-signals)
shows a second candidate: replace the full snapshot with `pane.get`
when the selected pane alone can supply equivalent authority evidence.
The historical 4,937.405 → 73.454 ms reduction includes bypassing a quiet
refresh interval. This trial has not measured a comparable speedup for
the authorization path. Preserve continuity protection, target/session
and foreground qualification, and window identity. Use the existing
full observation or refusal if the narrow response cannot prove them.

### Long-history seating recheck

The focused PostgreSQL 19 supplement reused the historical typed seed,
starting with 11,800 Events, three subscribed Worker peers and 24
historical registrations per Node. It used the same selection arguments,
ordered add → move → delete sequence, seven-second unary deadline and
12 warm calls per command after one warm-up. The current harness enrolls
the fixture Workers directly and omits the other commands that were
interleaved in December 16. Its timings therefore describe this focused
load. The historical census reported a maximum. With 12 warm samples,
nearest-rank p95 is the maximum in the current run.

| Command | Dec 16 p50 / max (ms) | Dec 16 connections / RPCs | Current long-history p50 / p95 (ms) | Current connections / RPCs |
| --- | ---: | --- | ---: | --- |
| **‡** Member add | 216.0 / 758.7 | 4 / 9 | 83.314 / 105.847 | 4 / 9 |
| **‡** Member move | 199.9 / 1,618.3 | 4 / 9 | 77.157 / 249.705 | 4 / 9 |
| **‡** Member delete | 194.4 / 1,944.9 | 4–5 / 9 | 66.576 / 127.043 | 4 / 9 |

All 39 invocations succeeded with four connections and nine RPCs.
The requested seating follow-up remains because this cost survives
the earlier improvements on other command families. None of the
current warm samples reached 500 ms. The measured limits therefore
leave these rows under the current timing threshold. The historical
SQL, full replay and writer-lock counts remain in the census. The
current client overlay counts transport work and does not remeasure
those Server counters.

The first seed port failed to compile against the current writer API.
After adapting it, the seed replay rejected the old fixed session ID
because the current fixture uses a different binding. The final overlay
uses the Member's actual verified initial seat. Both attempts stopped
before any timed seating command. Two disposable PostgreSQL containers
were removed after their runs.

Evidence includes the [live Message samples](../fixtures/command-latency-baseline/evidence/census-current-message.tsv),
[Message transport trace](../fixtures/command-latency-baseline/evidence/census-current-message.raw),
[long-history seating samples](../fixtures/command-latency-baseline/evidence/census-current-member.tsv)
and [seed and seating trace](../fixtures/command-latency-baseline/evidence/census-current-member.raw).

### Reuse of evidence held by the Worker

The Worker already holds an ordered view of pane, session and window
observations in
[`WorkerObservations`](../../../../apps/worker/src/observations.rs).
It invalidates the view when continuity is lost. The
[former Unix owned caller endpoint](https://github.com/Miraius-LLC/azami/blob/c76c90abd2fa8c6d22b955e730c765f830a75f51/apps/azami/src/owned_worker/unix.rs)
illustrated reuse in this trial. It used kernel peer credentials, checked
the live provider ancestry and foreground instance, and returned the
Worker-held launch identity while that launch was still registered. The
endpoint made a fresh foreground check. The stock Herdr CLI used a
different source of seat evidence in these traces. See the
[relay retirement record](../../worker/retired-unix-owned-codex.md).

The first experiment should reuse an authorized Worker-held observation
and its existing lifetime for the invocation. Measure four independent
quantities: Server connections and RPCs, foreground SQL exchanges,
CLI-to-Worker calls, and Herdr calls across both processes. Count
provider calls on the Worker too, so moving the same work out of the
CLI cannot look like eliminating it. Ordinary Prepare and Execute
continue to enforce current Server-side placement and authority.
Short-lived Member credentials, where still needed, require their
current revision and issuer checks. Windows and hosted variants must
keep their existing authorization and freshness contracts.

The earlier [Herdr cadence trial](../../herdr/observation-snapshot-cadence.md#decision)
observed persistent status-only changes within the five-second quiet
cadence plus the bounded read. The
[session update trial](../../herdr/pane-creation-notice-gap.md#results)
found session changes without lifecycle notifications. A cached Worker
view is therefore insufficient on its own to prove that the current
caller still owns the same pane and conversation. A safe reuse path
needs positive current evidence, invalidation for session and foreground
replacement, and refusal or a fresh qualified read on uncertainty.
The [Server unchanged-Snapshot optimization](../../server/worker-observation-admission.md#decision)
can omit a seat query because it receives fresh evidence before
making that decision. Apply that principle to Worker evidence
consumption. An unchanged stored value is not a freshness check.

### PostgreSQL-first round-trip count

Use PostgreSQL 19 as the primary count and elapsed-time fixture.
Keep SQLite as a transport cross-check. The current counts below are
from 23 successful CLI forms against a disposable PostgreSQL 19
Ledger, one invocation per form. These use the short Member fixture.
The earlier long-history seating run provides an independent check
of the 4/9 transport shape on 11,800 starting Events. The counts are
descriptive. The old census runs had different histories and workload.

Connection and RPC counts cover the CLI-to-Server path. SQL means
tagged foreground SQLx statements plus one inferred BEGIN for each
observed transaction completion without a logged BEGIN. It excludes
untagged background work and does not count PostgreSQL protocol
frames. Local Herdr calls count requests initiated by the CLI.
Owned-relay probes are separate attempts, including probes that
return without a usable owned launch.

The separate [PostgreSQL command census](../postgres-command-round-trips.md)
reports wire-level and driver exchanges on its own fixture. Keep
those counts with that experiment's attribution boundaries.

| Form | Dec 16 connections / RPCs / SQL | Current PG connections / RPCs / SQL | Current external calls |
| --- | --- | --- | --- |
| Team show | 1 / 2 / 13 | 1 / 2 / 11 | 2 Herdr subscriptions + 2 snapshots, 1 relay probe |
| Team list | 3 / 7 / 36–47 | 1 / 2 / 9 | 2 + 2 Herdr, 1 relay probe |
| Member list | 3 / 7 / 34 | 1 / 2 / 9 | 2 + 2 Herdr, 1 relay probe |
| Task read | 1 / 2 / 20 | 1 / 2 / 18 | 2 + 2 Herdr, 1 relay probe |
| Task wait, existing Result | 1 / 4 / 24 | 1 / 4 / 22 | 4 + 4 Herdr, 2 relay probes |
| Message read, latest inbox item or one ID | 3 / 6 / 32 each | 1 / 2 / 12 each | 2 + 2 Herdr, 1 relay probe |
| Message write to Member | 4 / 7 / 58–60 | 1 / 2 / 45 | 2 + 2 Herdr, 1 relay probe |
| Member add | 4 / 9 / 61 | 4 / 9 / 86 | 5 + 5 Herdr, 2 relay probes |
| Member move | 4 / 9 / 54 | 4 / 9 / 66 | 5 + 5 Herdr, 2 relay probes |
| Member delete | 4–5 / 9 / 54 | 4 / 9 / 66 | 5 + 5 Herdr, 2 relay probes |
| Team close, pre-R27 isolated shape | 1 / 2 / 12, historical Operator path | 1 / 2 / 708 | 2 + 2 Herdr, 1 relay probe |
| Worker status, installed service | — | 0 / 0 / 0 | 39–50 Herdr requests, 2 launchctl calls, 1 managed IPC, 1 Codex help child |

The [coverage matrix](../fixtures/command-latency-baseline/evidence/round-trip-coverage.tsv)
includes all 63 enumerated commands and the version flag. It has current
counts for 25 commands plus version. Forms in the same command family
can have different costs. See the
[full PostgreSQL rows](../fixtures/command-latency-baseline/evidence/round-trips-postgres.tsv),
[SQLite reference](../fixtures/command-latency-baseline/evidence/round-trips-sqlite.tsv)
and [local trace](../fixtures/command-latency-baseline/evidence/round-trips-local.tsv).
SQLite emitted no tagged SQL measurement through this collector, so its
SQL count remains unavailable. The remaining commands have coverage
notes and blank current counts. In particular, existing timing samples
for enrollment, lifecycle and setup do not establish their request counts.

The first targets under the Worker reuse policy are:

- **Worker status.** It already asks the managed Worker for status once.
  In these three live calls the CLI opened a separate provider observation
  and sent 39, 50 and 44 Herdr requests. Inspect whether that managed
  reply can include the running Worker's already-known provider and
  capability status, tied to the configured adapter and child generation.
  Keep normal service-manager checks when they are needed to distinguish
  an installed stopped job, an unavailable Worker and an active Worker.
  Count the Worker's provider calls as well as the CLI's.
- **Member read, wait and Message paths.** One qualified observation
  stream from the Worker could remove duplicate CLI discovery and Herdr
  subscriptions. Retain evidence at Prepare, Execute and body release as
  applicable. For the observed Herdr mode, a positive same-pane freshness
  mechanism has to cover changes that produce no lifecycle notification.
  Keep the scoped fresh read as fallback and measure how many calls remain.
- **Seating mutations.** The old seven-RPC Member path was eliminated for
  lists and Task completion, while seating still uses the separate
  discovery, credential preparation and exchange, Picker view and seating
  plan RPCs. Reuse the Worker's verified local binding and provider
  observation first. Then measure which Server calls can share a connection
  or exchange without bypassing the current seat, Role or placement
  checks. The current 66–86 SQL exchanges are a follow-up for per-RPC
  attribution. Their difference from the old census alone does not isolate
  the SQL overhead.
- **Team close before R27.** The old baseline spends up to five seconds
  polling the receipt state without a receiver. The tagged trace counted
  608 SQL statements and 100 inferred BEGINs. Check the count on the
  R27 revision before attributing this cost to the current command.
  The policy for a receiving subscribed window remains in force.

No optimization changes were included in these measurements. The
disposable PostgreSQL container was removed after both fixture runs.
