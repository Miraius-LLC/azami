+++
[[trials]]
date = "2026-12-21"
topic = "server"
trial_kind = "latency"
title = "Accept eight Tasks on one Worker subscription"
status = "Adopted"
reason = "Eight initial offers in all three pairs; median simulated handoff wait fell from 14.07 s to 28.56 ms."

[[trials]]
date = "2026-12-21"
topic = "server"
trial_kind = "latency"
title = "Resume the ninth through twelfth Tasks on capacity release"
status = "Adopted"
reason = "All four overflow offers skipped scheduled recovery in each pair; median simulated handoff wait fell from 8.06 s to 45.39 ms."
anchor = "capacity-wake-twelve-tasks"

[[trials]]
date = "2026-12-21"
topic = "server"
trial_kind = "latency"
title = "Preserve same-window capacity order on reconnect"
status = "Adopted"
reason = "The former stream checked the second Task first; the candidate reoffers the first Task before the second and shows no consistent burst regression."
anchor = "capacity-order-reconnect"

[[trials]]
date = "2026-12-21"
topic = "server"
trial_kind = "latency"
title = "Measure Task writer cost with a long shared-window Team"
status = "Adopted"
reason = "With no peer deferral, history fell from 2,004 to 2 rows and median writer time from 21.76 to 1.31 ms; a historical deferral still reads the peer."
anchor = "shared-window-writer-time"
+++

# Accept eight Tasks on one Worker subscription

Both the deployed revision and the comparison baseline reserve from one
Server subscription slot per Node. The Worker accepts one pending work
offer behind its active handler and has three separate pending Message
notice slots. These limits bound buffered payloads and keep a slow
subscriber from accumulating arbitrary work. An idle destination does not
free slots shared by the Node. Either layer can report capacity before input.

The Ledger stores an eligible deferral immediately. The Server fills in a
next-check timestamp only when the recovery scan sees that candidate and
schedules the check. Until then the CLI receives no timestamp, even though
automatic recovery is possible. A later timestamp in a field report does
not identify which queue filled or establish how long the scheduler waited.

## Preregistration

Compare `56e92251` and the bounded eight-Task candidate on the shared
Linux development machine. Use the same test-profile binary fixture, one
SQLite Ledger in memory, eight independent seated Members on one eligible
Node, and a subscription that starts reading after the burst is submitted.
Create and dispatch each Task through the existing durable command and
reservation APIs. Drain the first offers, then let the existing same-generation
recovery deliver any deferred offers. Simulate the Worker readiness response
and record a pane handoff for each offer. Time from the start of creation
through the last simulated pane handoff receipt, with no native application
or model. Also count initial reservations, deferrals and unique Task handoffs.
A separate Worker supervisor test must accept the eight distinct offers in
order without changing one-at-a-time input.

Run one warm-up and three serial A/A and A/B pairs, alternating A/B order.
All timed comparisons must see the same eight Task IDs and one offer for each
Task, including deferred originals that recover to successor Delivery IDs.
Compare maximum A/A difference and the paired change. Adopt if the eight
normal Tasks use no overflow and guards still refuse overflow at the new
limit. Record stopped attempts and distinguish handoff availability from
agent turn-start.

## Conditions

- Targets: `apps/server/src/workers/tests/capacity.rs:9` exercises
  `apps/server/src/workers/registry.rs:613`. The Worker queue is tested
  separately at `apps/worker/src/connection/tests.rs:1128` and implemented
  at `apps/worker/src/connection.rs:1356`.
- Revisions: baseline `56e92251` with the candidate's unchanged Server
  fixture overlaid, and candidate `407fbfbf`. The subsequent `484c0ca1`
  changes only a Worker test fixture and `bcc8177c` changes only a CLI test fixture.
  The baseline and candidate Server test
  binaries have SHA-256
  `feb4c95792cd1e86b3d3f90940cc27851611c26d489394a0c4e3ae65806badcf` and
  `b063a531e96b5bce6fd2cc818d9d3ca220d07de0c5914e786ecc9f03598a9657`,
  respectively.
- Linux x86-64 KVM development guest, Ryzen 9 9955HX, logical CPUs 0–31,
  kernel 7.3.6-3, Rust 1.100.1, default Cargo test profile with line tables.
  Runs were serial in the shared build and test slot. The 1-minute load during
  recorded samples ranged from 3.87 to 10.93. Background activity outside the
  slot was uncontrolled. Each invocation creates a new in-memory Ledger and
  warms its setup before starting the timer.
- Reproduction: run `cargo test --locked -p azami-server --lib
  eight_tasks_reach_one_worker_without_capacity_recovery -- --nocapture`
  at the candidate revision. For the baseline, overlay only
  `apps/server/src/workers/tests/capacity.rs` and its module declaration
  in `apps/server/src/workers/tests.rs`. The baseline reaches all eight
  distinct handoffs, then fails the assertion that all eight were initially
  queued. No real Worker process, terminal listener, or model is needed.

## Results

| Comparison | Baseline handoff time | Candidate handoff time | Initial offers (baseline / candidate) |
| --- | ---: | ---: | ---: |
| A/B 1 | 14,071.71 ms | 27.26 ms | 1 / 8 |
| A/B 2 | 14,063.12 ms | 28.56 ms | 1 / 8 |
| A/B 3 | 14,070.32 ms | 30.70 ms | 1 / 8 |

All three A/A and three A/B pairs completed. The largest within-pair A/A
difference was 3.25 ms. In the timed A/B pairs, baseline p50 was 14,070.32 ms
and p95 and p99 were 14,071.71 ms. Candidate p50 was 28.56 ms and p95 and
p99 were 30.70 ms. Tails use nearest ranks and describe these three samples
only. Each arm reached the same eight Tasks exactly once. The baseline
recorded seven initial capacity deferrals and exited 101 at the final
admission assertion. The candidate recorded zero initial deferrals and
exited 0. The reading side was deliberately gated for this test, so the
baseline's 1/7 split differs from the reported 5/3 split. One earlier
attempt stopped during warm-up because the sampler used an AWK reserved
name. The original failure and trace were retained and the parser was
corrected before recording the pairs. No timed sample was excluded.

The [sample rows](eight-task-worker-burst/samples.tsv) include warm-ups,
exit status, and observed load. The [checksum file](eight-task-worker-burst/SHA256SUMS)
records their SHA-256. Full transcripts and harness commands are restricted
because they contain development paths. Authorized readers can request them
from the maintainers with archive SHA-256
`a1357835752e252287fd96817418a933ca3b502e1e954cf9460e19eac78bf222`.
The fixture owns no persistent DB or listener. Its processes exited and its
rebuildable binaries are available in the shared test workspace.

## Decision

Adopt eight pending offers at both layers while keeping Worker input
serial. At this size the test no longer needs capacity recovery and the
measured difference is larger than the observed A/A spread. True overflow
continues to use the existing recovery schedule. When the next check has
yet to be scheduled, text reports automatic recovery and structured
output still carries a null timestamp. The admission limit is independent
of the machine. The measured wait depends on the fixture, load, and
recovery cadence. Real agent turn-start latency was not measured.

## Revisit conditions

Revisit the limit if measured larger Teams regularly exceed it, or if
memory profiling shows a cost from buffering these payloads. Repeat this
fixture at matched burst sizes and measure live submission separately
before using the fixture's timings to predict production wait.

<a id="capacity-wake-twelve-tasks"></a>

## Follow-up preregistration

Use the same in-memory SQLite Ledger and Task submission path with twelve
distinct Members on one subscribed Node. Hold the subscription while
creating the Tasks. Compare `2b6a86b2` and capacity-triggered recovery,
holding the eight initial slots fixed. After draining the initial offers,
simulate the established readiness check and record each handoff in the
Ledger. Track initial offers, ordered recovered Tasks, checks with a
scheduled timestamp, and elapsed time through the last handoff. Run one
warm-up and three A/A and A/B pairs, serially, alternating A/B order.
The regression freezes the recovery clock and requires Items 9–12 to
reach handoff in order and without a scheduled timestamp. Real terminals
and agents are outside this fixture.

### Follow-up conditions

The target is the capacity-triggered check in
`apps/server/src/workers/registry/recovery.rs:194` and the twelve-Task
fixture in `apps/server/src/workers/tests/capacity.rs:32`. Baseline
`2b6a86b2` and candidate `0c4cfad9` submit Tasks through the same
Server command path with an initially unread subscription. Invoke
the fixture with `cargo test --locked -p azami-server --lib
twelve_task_capacity_burst_trial -- --ignored --nocapture`.
The baseline overlays the twelve-Task measurement fixture. Correctness
tests freeze the recovery clock separately from the measurement. The
subscription-side test creates and completes 33 earlier Tasks on the same
Node so the post-commit wake must reach past the first historical page.
The Worker-side test simulates four pre-input capacity deferrals and
signals the same progress handler used by the Worker RPCs.

Paired samples used the shared test slot on an Apple M5 Pro Mac with
18 logical CPUs, macOS 27.3 (Darwin 27.3.0), Rust 1.100.1, the default
Cargo test profile, and an in-memory SQLite Ledger. The samples ran
serially without CPU pinning, and load outside the slot was uncontrolled.

The comparison moved to macOS when the Linux slot was busy. The first
Linux attempt stopped before sampling because the workspace shim did not
trust the archived checkout. The baselines and candidate were rebuilt
on macOS. Their binary SHA-256 values are
`8bac6cc1d29f91dd0d5eddff8c164aa8ea86f91ba13f6b05f119efc3429f2e7b` and
`138e3a45164790f68913512b5e4f02aae7bffd5cc9cfcde87743d3f5bb3ce303`,
respectively.

### Follow-up correctness

The unmodified scheduler handed off the first eight and then could not
complete the frozen-clock test. The candidate completed both twelve-Task
tests, with the original Task IDs in order, one handoff each and no
scheduled time for checks 9–12. The macOS Server library suite passed
132 tests with 20 ignored, including external-database and manual-trial
cases. Both paths use the existing read-only readiness check, successor
transaction, and fenced admission. An unsuccessful check retains
ordinary backoff. The Server holds an event sequence hint rather than a
second in-memory copy of queued Tasks. The eight pending slots at each
layer are retained. Real terminal input, multiple concurrent Teams and
production load were outside the fixture.

### Follow-up results and decision

| A/B pair | Baseline handoff time | Capacity wake handoff time | Checks with scheduled times (baseline / capacity wake) |
| --- | ---: | ---: | ---: |
| 1 | 8,057.75 ms | 49.44 ms | 4 / 0 |
| 2 | 8,057.82 ms | 45.39 ms | 4 / 0 |
| 3 | 8,049.76 ms | 32.78 ms | 4 / 0 |

All three A/A and three A/B pairs completed after the specified warm-ups.
All arms initially offered eight Tasks and recorded twelve distinct
handoffs. No timed sample was excluded. The largest within-pair A/A
difference was 24.57 ms, and the paired differences ranged from
8,008.31 to 8,016.99 ms. Baseline p50 was 8,057.75 ms, with p95 and p99
both 8,057.82 ms. Capacity wake p50 was 45.39 ms, with p95 and p99 both
49.44 ms. The tails are descriptive nearest ranks from three samples.
The one-minute load in the recorded runs ranged from 19.20 to 21.78.

Adopt the capacity wake. All four overflow Tasks avoided their first
scheduled retry in every pair and the effects exceeded A/A variation.
The exact wait is machine- and workload-dependent. The same result in the
frozen-clock tests does not depend on elapsed wall time. On missed
notifications or failed checks the existing recovery scan remains
available. Revisit with multiple Teams and real terminal submissions if
those paths still report waits after the Worker makes progress.

The [paired rows](eight-task-worker-burst/capacity-wake-samples.tsv) and
[checksums](eight-task-worker-burst/SHA256SUMS) include the warm-ups.
Authorized readers can request the restricted raw archives from the
maintainers with SHA-256
`2c8ffd20ad8ba97e4b350d27c090ea77c554c03d7abdca3a06efe2b1b36b5126`
(macOS samples and harness) and
`2afec181a137e2aa637a49531dcf9607308a94260293f8c80232638d26aea000`
(Linux red test and stopped attempt). The fixtures' processes exited
with no persistent Ledger or listener. Rebuildable binaries remain in
the shared test workspace.

<a id="capacity-order-reconnect"></a>

## Reconnect ordering preregistration

Compare review head `01245ab8` and the reconnect ordering fix with the
existing in-memory SQLite burst tests. Measure eight and twelve Tasks
from creation through the final simulated handoff. Use one warm-up for
each size and revision, then three serial A/A baseline pairs and three
alternating A/B pairs. Keep initial offers, distinct handoffs and
scheduled checks as correctness counters. Compare timing with the local
A/A spread and report the earlier medians as historical context.

Measure Ledger history reads in the actual Task creation writer using
the existing awaited-statement and returned-row counters. Use two Teams
seated in the same window, two Events in the issuing Team before Task
creation and 2,002 Events in the peer Team. Compare the peer with and
without a prior non-capacity delivery deferral. Use a fresh Ledger and
one measured Task per revision and peer-history case. Measure the same fixture at both revisions.
An unchanged statement count with rising rows is evidence of replay
work. Keep the reconnect decision tied to the order regression; do not
infer production latency from the local fixture.

### Reconnect comparison conditions

The burst tests are in `apps/server/src/workers/tests/capacity.rs:12`
and `:42`. Run the Server library tests
`eight_tasks_reach_one_worker_without_capacity_recovery` and
`twelve_task_capacity_burst_trial --ignored`, with `--nocapture` to
collect the counters. The writer measurement is
`packages/storage/src/ledger/delivery_scan_tests.rs:224`. Run the Storage
library test `shared_window_task_creation_read_trial --ignored --nocapture`.
The measured query is in `packages/storage/src/ledger/recovery.rs:175`.
Prepare the baseline from `01245ab8` with only the measurement fixture
overlaid. The candidate is `05b724c9`, including `a0af8cea`'s
shortcut for Teams with no delivery deferrals. The final candidate `8ed6c0eb` also reuses
each peer Team projection within a recovery page. It uses a separate
window for the existing ordinary reoffer fixture so it can still test
that path without bypassing the new ordering rule. Repeat the paired
comparison for the final candidate with the same baseline binary.

Run serially in the shared check slot on an Apple M5 Pro, 18 logical
CPUs, macOS 27.3, Rust 1.100.1 and the default test profile. Use fresh
in-memory SQLite fixtures for each invocation. The one-minute host load
was 4.39 after the first series and 4.61 after the final series. There was no CPU pinning
and outside load was uncontrolled. An initial attempt collected
candidate row counts but stopped before paired timing because the
baseline build reused a target directory with candidate artifacts.
Rebuild with separate targets. Both builds and all observations below
then completed. Server test binary SHA-256 values:
`069f59794c5677087bf9acb81e883fe2f080deb71ba138410cbb7693827ce2b5`
(baseline),
`f994fdfda4064e691ffb01085c44d71bfc2ffbec318e1aa26f994d6560009add`
(first candidate) and
`394a340b5bdfc832901e4c4f6dacdefcdd2d9c2b8907a5fddf8fd5efc4aa52ac`
(final candidate).

### Reconnect comparison results

| Trial and Tasks | A/A max difference | Baseline p50 / p95 / p99 | Candidate p50 / p95 / p99 | Candidate minus baseline, each pair |
| --- | ---: | ---: | ---: | ---: |
| First 8 | 1.34 ms | 8.33 / 9.62 / 9.62 ms | 8.52 / 10.01 / 10.01 ms | +0.39, +0.19, +0.29 ms |
| First 12 | 1.51 ms | 22.10 / 23.72 / 23.72 ms | 21.36 / 21.47 / 21.47 ms | −0.63, −2.36, −0.32 ms |
| Final 8 | 0.48 ms | 8.18 / 8.26 / 8.26 ms | 8.34 / 8.46 / 8.46 ms | +0.28, +0.08, +0.05 ms |
| Final 12 | 2.86 ms | 21.87 / 22.25 / 22.25 ms | 22.07 / 22.70 / 22.70 ms | +0.17, +0.45, +0.20 ms |

All three A/A and three A/B pairs for each size and revision completed with eight
initial offers, the expected distinct handoffs and zero scheduled
checks. The tails are descriptive nearest ranks from three samples.
There was no repeatable regression beyond A/A spread. The earlier
28.56 ms and 45.39 ms medians came from separate trials under different
conditions, so the numerical gap cannot establish a speedup.

| Prior deferral on the peer Team | Baseline history reads / rows | Both candidates history reads / rows |
| --- | ---: | ---: |
| None | 2 / 2,004 | 1 / 2 |
| One `worker_unavailable` deferral | 2 / 2,004 | 2 / 2,004 |

The issuer's Task creation held the writer in each case. A past deferral
can select the entire peer history even when the peer has no capacity
waiter. These are history reads and returned Events, not every SQL
statement or the database's internal row visits. The counts are from
SQLite. No PostgreSQL row count or shared-window latency was measured.

[Paired timing rows](eight-task-worker-burst/reconnect-burst-samples.tsv),
[history counts](eight-task-worker-burst/reconnect-shared-window-reads.tsv)
and [checksums](eight-task-worker-burst/SHA256SUMS) are preserved together.
The first and final timer output SHA-256 values are
`4f471842bac3aa3f1cf84e455f426ede467a908481855d60632fd5be9a2ecee6`
and `c2adc05428f250514d0c2d4a2137f413d6767587f4ba86349521f6dfb12ac3be`.
The original baseline, first and final history-test logs have SHA-256
`2a3678ef242384dc16330ff1d24cc9a35e7ab8e89829099528f74b965abf3beb`
`443c9f7fd4a6d02f5281dec359f36eaf633b3e6200b5d9b34f79eefd6a2964d0`
and `f5c6fd0b19376600123d627347ade7d1f1177c8d09c20b1d982dc54449b6fb96`.

### Reconnect decision and revisit conditions

Adopt the reconnect ordering fix. The regression loses the subscription
after the head's successor commits and before input admission. The prior
code issues the later Task's check first. The candidate reoffers the
original head on the replacement subscription and then delivers the
later Task, once each. The burst fixture shows no consistent timing
penalty. Retain the measured peer-history case as evidence of the separate
writer cost. Revisit that case with the same Task writer and a long peer
with historical deferrals if real shared windows experience slow Task
creation. Require comparable ordering and fewer returned history rows
before adopting a different lookup.

<a id="shared-window-writer-time"></a>

## Shared-window writer timing preregistration

Time one Task creation from entry into the Storage writer until it returns.
Keep the same 2,002-Event peer, both deferral cases, and the history
counters from the reconnect comparison. Fixture construction and event
count validation run before the timer. Compare the `01245ab8` review head
and `8ed6c0eb` with the same timer added to the existing ignored test
in both arms. After one warm-up each, collect three serial A/A and A/B
pairs, alternating A/B order. Report p50 and descriptive nearest-rank
tails. Compare the timed differences to baseline spread and support
any claimed reduction with the history row count. This times the
in-process Task writer, including its commit, rather than command
startup or end-to-end CLI latency.

### Conditions and results

Use the same isolated macOS test-profile conditions described above.
The shared check slot ran serially. Host load was 2.32 at completion.
The timer excludes fixture creation, warm-up reads and the final
assertion that the new offer is fenced. All three A/A and A/B pairs
completed, with the expected history rows and unique Task in every
sample. Run the Storage library test
`shared_window_task_creation_read_trial --ignored --nocapture`.
SHA-256 of the timing binaries was
`f655d299b4030353b4d0f8d224be10837a401aca1db06e96b677aa486d6bd013`
for the baseline and
`fe5b036d81f88dfa10c56f89ae43eff81c216df12f93284ffc71408b95b3a21c`
for the final implementation with the same timing fixture.

| Prior peer deferral | A/A max difference | Baseline p50 / p95 / p99 | Candidate p50 / p95 / p99 | History rows |
| --- | ---: | ---: | ---: | ---: |
| None | 1.00 ms | 21.76 / 22.08 / 22.08 ms | 1.31 / 1.37 / 1.37 ms | 2,004 → 2 |
| One non-capacity deferral | 1.61 ms | 21.53 / 23.53 / 23.53 ms | 21.75 / 21.93 / 21.93 ms | 2,004 → 2,004 |

The [samples](eight-task-worker-burst/shared-window-writer-time.tsv)
include warm-ups. The raw TSV SHA-256 was
`c203187fbfe33a54187e4510bde6165af274d12e5a43c69ac95a37949964442b`.

### Decision and revisit conditions

Retain the no-deferral shortcut. It saved 20.36–20.70 ms per pair
in the synthetic fixture, above the A/A spread. A historical deferral
keeps the replay cost. Two pairs in that case moved by less than
0.41 ms and one moved by −1.78 ms. The sample gives no consistent
improvement there. Revisit with the same fixture if shared windows
with historical deferrals exhibit slow Task creation in use.
The history counts are specific to the fixture while its elapsed
times also depend on the machine.

The earlier PostgreSQL multi-Team CLI statement-count trial stopped in
fixture setup. It closes each added Team before the fixture Worker
subscribes to receive closure notices. In the retained disposable
database, the failing close Command had exactly one stored range and
one `run_ended` Event, about 5.02 seconds after the last notice was
recorded. All four notice deliveries for that Team still waited.
The CLI returned exit 9 with the existing inspection guidance. The
fixture exercised the bounded notice wait. The close took effect and
the CLI received no definitive reply. This trial produced no multi-Team CLI statement
counts. It provides no evidence of a failed or duplicated close or a
capacity-order regression.
