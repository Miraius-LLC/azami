+++
[[trials]]
date = "2026-12-30"
topic = "server"
trial_kind = "latency"
title = "Attribute Formation read latency by phase on PostgreSQL"
status = "On hold"
reason = "Warm p95 stayed below 150 ms; status projection dominates absolute show latency, while the CLI remainder and Prepare can dominate individual tails."
revisit_when = "Repeat with a real terminal host, concurrent work, and stage-specific timers before assigning production tail latency."
anchor = "formation-cli"

[[trials]]
date = "2026-12-30"
topic = "server"
trial_kind = "latency"
title = "First observation Snapshot with 25 and 50 panes"
status = "On hold"
reason = "Deferred to the next release cycle. All 80 requests were accepted, and the largest used 26.93% of the five-second RPC budget on this fixture."
revisit_when = "Repeat with changed observations, real host enumeration, and varied link delay if p95 approaches 2.5 s."
anchor = "initial-snapshot"

[[trials]]
date = "2026-12-30"
topic = "server"
trial_kind = "latency"
title = "Reuse immutable Run handles for Team list"
status = "Declined"
reason = "Removing 29 deep copies improved paired median CLI time by 3.41 and 3.48 ms. The improvement stayed within control variation."
revisit_when = "Repeat the paired Team list benchmark at a larger active-Team population. Measure allocations as well as warm p95 against the 100 ms release criterion."
anchor = "immutable-run-handles"

[[trials]]
date = "2026-12-30"
topic = "server"
trial_kind = "latency"
title = "Seek Task pages after the cursor"
status = "Declined"
reason = "Warm page projection improved by about 1 to 2 ms and delayed continuation p95 rose from 66.56 to 83.82 ms."
revisit_when = "Repeat first and continuation pages on deeply paginated histories. Check identical output and cursor, and compare warm p95 and A/A spread against the 100 ms release criterion."
anchor = "task-page-seek"

[[trials]]
date = "2026-12-30"
topic = "server"
trial_kind = "latency"
title = "Compile the instrumented fixture"
status = "Stopped"
reason = "The test crate did not depend on the URL type; cargo exited 101."
revisit_when = "Use the standard library for rewriting the loopback-only fixture URL, as in the completed trial."
anchor = "setup-attempts"

[[trials]]
date = "2026-12-30"
topic = "server"
trial_kind = "latency"
title = "Connect the initial disposable PostgreSQL pilot"
status = "Stopped"
reason = "Administrative login returned SQLSTATE 28P01 and exit 101."
revisit_when = "Use an explicitly selected free loopback port, as in the completed trial."
anchor = "setup-attempts"

[[trials]]
date = "2026-12-30"
topic = "server"
trial_kind = "latency"
title = "Pilot paired command output"
status = "Stopped"
reason = "The pilot compared a changing observation age and exited 101."
revisit_when = "Compare both arms within the same round, excluding only elapsed age and its source timestamp, as in the completed trial."
anchor = "setup-attempts"

[[trials]]
date = "2026-12-30"
topic = "server"
trial_kind = "latency"
title = "Launch the queued instrumented script"
status = "Stopped"
reason = "The shell file lacked an executable bit and the runner exited 126."
revisit_when = "Invoke the script through an explicit POSIX shell, as in the completed trial."
anchor = "setup-attempts"
[[trials]]
date = "2026-12-30"
topic = "server"
trial_kind = "latency"
title = "Start the earlier disposable PostgreSQL latency survey"
status = "Stopped"
reason = "The shell rejected a quoted readiness counter and exited 1 before recording samples."
revisit_when = "Correct the readiness counter, verify PostgreSQL 19 accepts a local probe, and rerun the intended survey."
anchor = "setup-attempts"

[[trials]]
date = "2026-12-30"
topic = "server"
trial_kind = "latency"
title = "Skip Receipt history when the Task page has no Receipt targets"
status = "Unmeasurable"
reason = "Both instrumented page shapes had Receipt targets, so zero samples used the empty-target branch."
revisit_when = "Pair runs on an empty-target page with the same history, checking output parity and measuring projection and warm CLI p95."
anchor = "empty-receipt-targets"

[[trials]]
date = "2026-12-30"
topic = "server"
trial_kind = "latency"
title = "Batch seat checks for the initial observation Snapshot"
status = "Adopted"
reason = "The initial Snapshot used one Ledger read at both widths. At 50 panes the paired PostgreSQL median went from 322.40 to 4.03 ms."
anchor = "batch-initial-seat-checks"

[[trials]]
date = "2026-12-30"
topic = "server"
trial_kind = "latency"
title = "Compile the initial Snapshot batch candidate"
status = "Stopped"
reason = "Three internal call sites were missing the new snapshot argument. The compiler stopped before timings were recorded."
revisit_when = "Pass the existing per-pane fallback at those call sites, as in the completed trial."
anchor = "batch-initial-seat-checks"

+++

# Initial observations and Formation reads on PostgreSQL

## Preregistration


Target the real CLI, an isolated Server, a disposable PostgreSQL 19
database, and the existing terminal substitute. Measure the CLI at
`apps/azami/src/main.rs:1785`, `apps/azami/src/main.rs:2430`, and
`apps/azami/src/formation_entry.rs:92`. Use baseline
`33264869bbc9d3b27a12adc134d407c785fb0376` plus trace-only changes. Seed
29 active Teams, two seats per Team, four Nodes, and 63,550 synthetic
events in addition to seating events. No private data is copied. The
fixture mixes open Tasks, Progress and Message events. It is a
cardinality match and does not reproduce production's exact event mix,
TLS, local process load, or delivery queue state.

Use one PostgreSQL TCP relay for both delay groups. Forward responses
without a timer in control and add a 600 microsecond timer per response
chunk in the second group. Calibrate the actual round-trip difference
using 20 warm checks with the identical relay. Report the actual backend
delay; timer granularity, multi-packet rows, and the VM can increase
delay beyond the nominal timer. Use the same database for the four CLI
forms, including the cursor continuation when present. Take 60 successful
or failed observations per cell after three warm-ups. Match the samples
by trial identifier across the CLI and Server. Report p50 and nearest-rank
p95, and the slowest three samples per 60. Rank their stages both by
elapsed time and by the excess above that command and arm's stage
median. Capture Server-side SQLx query
elapsed and count when tracing supplies it. SQLx statement time includes
I/O and decode at this boundary, and does not include every pool/protocol
operation. Record read transaction setup and completion separately from
statement time. Setup includes pool acquisition, and is not a pure
network measurement. Connector time is part of Prepare.

For the initial Snapshot, start a fresh generation and Deliveries
subscription each time. Report the request itself separately from
handshake and subscription. Compare 25 and 50 windows at both delay
settings, 20 repetitions each. Preserve current observations and
eligible seat proof, and record any failed reply within the 5-second
budget.

Prototype Team list by passing the cached Run by Arc rather than deep-copying
it. Prototype Task list by seeking after the cursor and short-circuiting an
empty receipt set. Run eight A/A pairs with the two controls executing
the baseline implementation before the A/B block. Alternate arm order
for the same CLI inputs and
compare identical complete output. Keep a closed-over baseline form for
the other commands. Treat an observed effect below routine variation or
below 100 ms warm p95 as a low priority unless the change removes an
established repeated cost at negligible implementation risk. Stop
when exits, cursor, scope, or delivery behavior differ. No experimental
changes go into the repository's product branch.

## Conditions

Apple Silicon macOS 27.3 with 10 logical CPUs and 64 GiB of host memory,
plus a local disposable Linux VM running PostgreSQL 19. The VM used the
local runtime defaults and no host mounts. CPU range, concurrent load,
and process scheduling latency were not measured. Rust 1.101.0
(4fe83d837), Cargo test profile with debuginfo and no optimization. The
Server and CLI use identical binaries for both prototype arms. Two
background simulated Nodes send heartbeats at a five-second interval
after connecting with 19 and 12 windows. The large synthetic Node uses
50 windows during the CLI phase. The fourth Node is the CLI fixture's
Worker. Sustained background heartbeat success was not separately
quantified. Build/queue time, fixture insertion and observation
setup are excluded. A one-round pilot checks shape and trace plumbing
before measured samples. The measured Team list baseline adds an Arc
allocation around each deep clone to share the same return type as the
candidate. Task list compares equivalent boxed iterator wrappers to keep both
paths in one binary. The shipping forms need neither addition.

<a id="setup-attempts"></a>

## Setup attempts

The earlier PostgreSQL survey launcher also stopped before timing. Shell
arithmetic rejected the quoted readiness counter, and the launcher
exited 1. A corrected launcher completed the earlier survey in a
fresh disposable service. Those results are separate from the
comparisons below.

The uninstrumented build completed with exit 0. The first instrumented
build exited 101 at compile time because the relay used a URL type that
the test crate did not depend on. The relay now rewrites the explicitly
loopback-only fixture URL using the standard library. The next compiled
pilot reached PostgreSQL 19.0 but exited 101 on the administrative
connection with SQLSTATE 28P01. No samples were produced. Other isolated
VMs were active, so the retry uses an explicitly selected free host port
rather than the automatic container port. Port collision is a hypothesis.
Both attempts produced zero usable timings.

The next run seeded the full fixture and completed all 40 zero-delay
Snapshot samples. It stopped after the first CLI warm-up and the next
status call, because a repeated output comparison found a changing
observation age. The actual difference was 51,474 versus 52,256 ms. The
final harness compares the paired CLI results within each arm order.
It ignores the observation age and its source timestamp for parity;
the observation's availability, continuity, and other response fields
remain in the comparison. A retry acquired the serialized check slot
but returned exit 126 before starting its shell script. The executable
permission bit was absent. The next invocation uses an explicit POSIX
shell and keeps both stopped logs.

## Results

<a id="initial-snapshot"></a>

### Initial Snapshot

All 80 first Snapshots returned Accepted. The delayed group used the
600 µs response-chunk timer. The warm pooled SELECT 1 probe, including
pool acquisition, was 1.15/1.81 ms p50/p95 without the timer and
3.97/4.05 ms with it. This measures an operation and does not estimate an
individual network round trip. The SQL count includes transaction endings
logged by SQLx. Transaction beginnings and pool operations have separate
timers.

| Relay | Windows | Accepted / attempted | Hello p95 (ms) | Subscription p95 (ms) | Snapshot p50 / p95 / p99 (ms) | Max as share of 5 s | Median read transactions / logged SQL records |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Undelayed | 25 | 20 / 20 | 5.08 | 3.41 | 232.62 / 382.34 / 487.16 | 9.74% | 75 / 151 |
| Undelayed | 50 | 20 / 20 | 3.54 | 3.43 | 373.95 / 507.48 / 546.87 | 10.94% | 150 / 301 |
| Delayed | 25 | 20 / 20 | 6.45 | 5.22 | 624.63 / 643.73 / 655.91 | 13.12% | 75 / 151 |
| Delayed | 50 | 20 / 20 | 6.20 | 6.05 | 1246.88 / 1301.07 / 1346.43 | 26.93% | 150 / 301 |

Nearest-rank p99 at 20 observations equals the maximum. For these
unchanged Adapter observations the measured count was three ledger read
transactions per qualifying pane. The calls at
`apps/server/src/workers/direct_delivery.rs:335` and
`apps/server/src/workers/rebind.rs:42` run per-pane work in the initial
report. Doubling the windows doubled the transaction count. The shortest
remaining portion of the five-second RPC budget was 3.6536 s. This comparison covers the Server RPC under synthetic observations.
Startup with local enumeration, changed conversation evidence, or concurrent
writes requires separate measurement. The loopback timings describe
the fixture and its two database relay settings.

The executable was `azami 0.0.3-dev`, revision
`33264869bbc9d3b27a12adc134d407c785fb0376` with audit instrumentation.
The measured executable SHA-256 is
`d158e62a22f9dded4734e7cb0246560259455e5cfcdedd59cbc1e29c64417b02`.
The fixture source SHA-256 is
`aa51f483e9edba7b61a39674e335604f6ae622ee22dc20eaaad957ee05c9c5a3`.
The shell's pre-build binary hash is for the prior instrumented build.
The disposable fixture created 63,550 synthetic Events in 45.590 s.

<a id="formation-cli"></a>

### Formation CLI

There were 600 baseline CLI invocations, 360 prototype invocations, 96
A/A control invocations, and 48 warm-ups. All 1,104 recorded commands
exited 0. Enrolled seats retained the same scope. The Task continuation
used the next cursor obtained from the first page. Every p95 uses nearest
rank. The connection measurement is inside Prepare and times the
connector, without TLS. Remaining CLI time includes spawn, configuration,
output, and uninstrumented work. Do not add the quantiles across stages.

| Relay | Command | Total p50/p95 (ms) | Local evidence | Connect | Prepare | Execute RPC | Formatting |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Undelayed | member show | 119.02/131.27 | 4.36/4.82 | 0.30/0.35 | 13.11/16.08 | 87.39/94.21 | 2.74/2.89 |
| Undelayed | team show | 119.94/135.06 | 4.28/4.94 | 0.30/0.35 | 13.07/14.55 | 87.97/98.44 | 2.64/2.80 |
| Undelayed | team list | 51.57/62.09 | 2.89/3.25 | 0.30/0.37 | 11.80/13.79 | 24.78/26.40 | 0.22/0.24 |
| Undelayed | task list | 46.40/50.06 | 4.23/4.70 | 0.30/0.36 | 13.04/14.03 | 15.09/16.32 | 2.74/2.86 |
| Undelayed | task list continuation | 42.19/46.92 | 4.23/4.58 | 0.29/0.37 | 12.81/14.74 | 13.27/14.31 | 0.37/0.40 |
| Delayed | member show | 138.98/147.99 | 4.37/4.89 | 0.31/0.36 | 22.15/25.79 | 96.91/103.00 | 2.76/2.89 |
| Delayed | team show | 136.72/143.71 | 4.28/4.77 | 0.30/0.38 | 21.81/25.20 | 96.07/101.92 | 2.62/2.73 |
| Delayed | team list | 67.90/77.11 | 2.86/3.21 | 0.28/0.34 | 18.89/21.22 | 33.79/38.90 | 0.22/0.24 |
| Delayed | task list | 62.87/71.26 | 4.26/4.91 | 0.29/0.37 | 21.99/24.45 | 21.80/24.07 | 2.71/2.83 |
| Delayed | task list continuation | 58.27/66.56 | 4.30/5.09 | 0.31/0.37 | 22.03/24.29 | 20.14/23.04 | 0.38/0.43 |

Every baseline Prepare logged four SQL statements. Execute logged five
for the status commands, four for Team list, and three for Task list.
SQL trace elapsed includes I/O and decoding. The pooled transaction
setup and completion spans overlap the statement spans. For example,
for member show the delayed and undelayed Execute SQL p50 were 13.26 and
7.49 ms respectively. The status projection, at a broader boundary than
the individual Report search, used about 72 ms p50 with and without
added delay.

Execute was the biggest stage in all twelve status calls in the slowest
5% by arm and command. Ranking the excess against each stage's median
gives a different picture. For undelayed member show, Execute led twice
and the uninstrumented remainder once. With delay, Prepare led twice
and Execute once. For team show, Execute led twice without delay and in
all three with delay. The remaining undelayed team show was led by
Prepare. One delayed member show had 178.18 ms total with 26.25 ms
above the usual Prepare, and its logged SQL took 28.62 ms against a
usual 11.23 ms. A second had 119.32 ms in Execute, including 89.52 ms
in history projection against a usual 72.27 ms. Team list and undelayed
Task list tails often grew in the uninstrumented remainder. In
particular, an undelayed Task list of 72.49 ms spent 39.57 ms in the
remainder while the history projection took 3.69 ms. For the longest
delayed continuation Prepare, logged SQL took 14.77 ms out of 54.47 ms,
against a 22.03 ms usual full Prepare. The experiment cannot assign the
remaining wait to pool, scheduling, or client and output work.

<a id="immutable-run-handles"></a>

### Immutable Run handles

Target `packages/storage/src/ledger/member_entry.rs:556` and
`packages/application/src/team_directory.rs:129`. The prototype keeps authorization and paging unchanged and uses
immutable cached Run handles. It removes 29 copies. Measured Run-copy p50 fell
from 1.42 and 1.45 ms to effectively zero in the two arms. Paired CLI
median savings were 3.41 and 3.48 ms. The corresponding A/A absolute
p95 differences were 12.08 and 10.21 ms. Standalone p95 moved from 62.09
to 53.72 ms and from 77.11 to 74.32 ms. The measured command gain is
within control variation. Decline this prototype for release latency.
Larger active-Team populations may justify a separate allocation trial.

<a id="task-page-seek"></a>

### Task page seek

Target `packages/application/src/run_reads.rs:602` and
`packages/application/src/run_reads.rs:1201`. The prototype seeks after the cursor and skips Receipt history for pages
with no Receipt targets. The observed first and continuation pages
both had targets, so the latter branch was not timed. First-page
projection p50 improved 1.84 and 1.92 ms, and continuation improved
1.08 and 1.06 ms. Paired CLI p50 improved 1.37 and 2.75 ms for the first
page and 1.08 and 0.51 ms for continuation. Delayed continuation p95
went from 66.56 to 83.82 ms even as the isolated projection became
faster. Decline the combined prototype because the command-level gain
was small and inconsistent.

<a id="empty-receipt-targets"></a>

### Empty Receipt target sets

The first and continuation page fixtures each had Receipt targets in
both relay settings. The prototype's empty-target shortcut therefore
produced zero timed samples. Its contribution remains unmeasured.
A follow-up needs an otherwise identical command whose page has no
Receipt targets, with output and cursor parity checked before timing.

## Decision

Defer investigation of batching the first Snapshot to the next release
cycle. The slowest accepted Snapshot left 3.65 seconds of the five-second
RPC budget in this isolated fixture. Retain the phase measurements as a
baseline and decline both CLI prototypes for release latency. Team list
eliminated copies but stayed within control variation. Task list saved
projection time, while delayed continuation p95 increased.

The timings depend on the host, Cargo profile and relay. The Event
and transaction counts describe the exercised paths. The experiment
uses loopback HTTP and a disposable database. Measurements of regular
HTTPS use belong to a separate workload.

## Revisit conditions


- Repeat the five read forms with the same histories on the intended
  release build and a real terminal host, reporting cold and warm
  arms separately. If warm p95 grows by 100 ms, find the stage driving
  the excess with a synchronous client/Server sample identifier.
- Repeat first Snapshot with 25 and 50 windows under verified live
  enumeration, changed conversations and background write load. Revisit
  batching when the representative p95 reaches 2.5 seconds or when
  response deadlines fail under reproducible conditions.
- Revisit immutable Run handles on a fixture with more active Teams
  when allocation volume or warm p95 materially affects the command.
  Revisit the page seek with more than two pages and an empty Receipt
  target set. Compare the same visible output and cursor in each arm.
  Keep the original 100 ms p95 criterion for a release latency change.

## Verification and retained evidence

The following test selector comes from the retained instrumentation
patch. The runner used a dedicated Cargo target with disposable
PostgreSQL 19.

```sh
cargo test --locked -p azami --test shared_entry_compat audit_full_latency -- --ignored --nocapture --test-threads=1
```

The isolated runner built and ran the focused fixture with 1 passed,
0 failed, and 147 filtered out. The runner, container removal, VM stop,
and VM data deletion all exited 0. PostgreSQL reported 19.0. The image
digest was
`sha256:a3b48114862b375a73475637947e96ac529f8833eb805f85e9b3c7257e5f03e8`.
The two review patches pass an apply check against the baseline.
The paired benchmark exercised their equivalent instrumented versions.
Verification was limited to the instrumented fixture. The cleaned patches
and platform-wide checks remain unverified.

The restricted originals contain the runner logs, stopped attempts,
statement and stage samples, fixture, instrumentation, and prototype
patches. Contact the maintainers with the matching SHA-256 to obtain
the archive. The published tables use synthetic inputs.

| Original | SHA-256 |
| --- | --- |
| Completed trial log | `4ebbf1502f27ccc2ca84a1d9bdb86ae3afd98f080aed21ade06d3dd5db0f2622` |
| Instrumentation patch | `9bbbc1663396f9e2ff5118c9cce3db551d0f6e4a6ec24b3afc2e488a50950cea` |
| Team list prototype patch | `94144d8178b5a483c7e5e3a6a26e640cd17438ed66dc1d5a46228a02c207305d` |
| Task page prototype patch | `9904e3bc636fae02652efb7e551092d69e76232b7708eb066986f4d6d39a2e4d` |
| CLI samples | `2c347454f80fbc2c8ca584b30f56aa023b095c54531ded30bb07c686bcdd49c4` |
| Snapshot samples | `fcca0c67aa12ebc0a526aee2d9b28d31c8ebc26c2deed58b506b050acd250112` |
| Stopped earlier survey launcher | `ca987acc832b307f728872f6f73e7656f1699236b3d80e0da7be07d8df842cf4` |
| Stopped fixture compile | `53dcfa4198009609e524ac7a3123caf0bdbc8561b562681e92cefbb312dffbd1` |
| Stopped PostgreSQL login | `fba0868a6a568775aa1f7428afa098a36783abdf0d239356ef26d0de87a9df20` |
| Stopped CLI parity comparison | `557393d056d9d2781a5e2533a4fcbbe1ad6181641eac235a915a6e365361f35a` |
| Stopped runner launch | `9d23ba85779220c1779c6f9c7a7371c8be1bbf8881eab513fe6623c200c1541e` |

The [conflicting window comparison](conflicting-window-heartbeat-cli.md)
covers established Heartbeats and concurrent CLI calls separately.

## Batch initial seat checks

On 2026-12-30, a local Worker connection sent a real ReportObservations
RPC with the first Snapshot containing 1 or 50 distinct unseated panes.
The fixture timed the RPC after enrollment and counted Ledger read
transactions. An initial Snapshot should take one read at both widths.
The baseline used three reads per pane. The batch reads Node seats and
attachment history together. Writes for candidates still recheck the
current Ledger.

Both arms used the same Apple silicon host (18 logical cores, macOS
27.3, Rust 1.101.0) and a disposable PostgreSQL 19 instance. The host
was shared, and this experiment used direct loopback without the
latency relay used for the earlier baseline. The baseline and candidate
were built from instrumented snapshots
`568c39d4e922d163961732c3da163a21dc23cb19` and
`4f37dc6d2905e90314a899c57c9d3d8b1d01d26a`, respectively. Their
binary SHA-256 values were
`afb3d6c00660bcb300593dadc3c20772c91f0ed3107e941a0898d6b158a71416`
and `1ccf961c047455e43433b2a0c42baedc6877d2cf391201dea6c60afbb162ea8d`.

The test was
`workers::team_directory_tests::window_seating::postgres_initial_snapshot_reads_unchanged_seats_in_one_batch`.
Set `AZAMI_J23_TRIAL=1` and run it with `--ignored --nocapture` for
timing on both arms. Run one warmup on each arm, three A/A pairs, then
three A/B pairs with alternating order. See the [raw samples](initial-observation-reconnect-samples.tsv).

| Panes | Baseline reads | Batch reads | A/A max absolute difference | A/B baseline median / p95 | A/B batch median / p95 |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 3 | 1 | 1.53 ms | 12.08 / 12.63 ms | 6.05 / 6.06 ms |
| 50 | 150 | 1 | 17.54 ms | 322.40 / 331.41 ms | 4.03 / 4.27 ms |

The p95 uses nearest rank and is the maximum of three points.
SQLite also measured one read at both widths. This supports batching
the first Snapshot. The trial does not estimate production tail latency
or the cost of writes for changed seats. The first candidate build
failed before timing at three call sites. The measured candidate
passed the SQLite and PostgreSQL regression tests.
