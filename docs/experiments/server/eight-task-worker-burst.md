+++
date = "2026-12-21"
topic = "server"
trial_kind = "latency"
title = "Accept eight Tasks on one Worker subscription"
status = "Adopted"
reason = "Eight initial offers in all three pairs; median simulated handoff wait fell from 14.07 s to 28.56 ms."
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
