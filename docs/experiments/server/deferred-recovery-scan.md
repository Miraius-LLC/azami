+++
[[trials]]
date = "2026-12-20"
topic = "server"
trial_kind = "diagnosis"
title = "Deferred Task discovery after Worker reconnects"
status = "On hold"
reason = "Short Worker generations prevented discovery in the larger histories. No product change was evaluated."
revisit_when = "Repeat this fixture with direct deferred-candidate lookup. Require the target to enter the schedule before a two-second reconnect at 3,000 completed registrations and verify exactly one fenced successor under concurrent recovery."

[[trials]]
date = "2026-12-20"
topic = "server"
trial_kind = "diagnosis"
title = "Prepare file-backed deferred recovery samples"
status = "Stopped"
reason = "The first fixture exited before collecting samples because the SQLite file URL was incomplete."
revisit_when = "Open the disposable SQLite file with create enabled, then repeat the registered recovery scan."
anchor = "invalid-file-url"
+++

# Deferred Task discovery after Worker reconnects

The measurement probe was outside develop.

Target: apps/server/src/workers/registry/recovery.rs at the deferred recovery scan. The historical source line is Unverified. There was no changed-code A/B arm.

## Preregistration

Registered on 2026-12-20 before collection. Test whether replaying the
Node's historical registrations from the beginning after each reconnect
can leave an eligible Task in `checking_native_route` without a scheduled
retry. The stock baseline is `3758357f8b0d83c4b59e1d15ed8b40e667ac49cd`.
There is no product candidate. Run the production Server subscription
and storage code with a synthetic Worker, a disposable SQLite ledger,
and no provider input. Check that the target has a confirmed
non-submission following admission. Put 30, 300, or 3,000 completed
Task deliveries for the same Node before the target. Spread older Tasks
across Teams of at most 32 to bound fixture construction and history size.

Measure elapsed wall time from opening the first Worker generation to the
first target entry in the Server's retry schedule. Compare two same-revision
uninterrupted samples per history size with two samples each with a new
generation every 2 or 15 seconds. Alternate the control order. In the
reconnect cases, stop after three 2-second generations or two 15-second
generations. Report a missing entry as censored at that horizon. The
uninterrupted limit is 150 seconds. Support the mechanism only if the
uninterrupted trials discover the target and shorter generations prevent
discovery when the history is sufficiently long. Reject the mechanism as
an explanation of permanent failure if long-enough generations cannot
discover the target. Keep invalid attempts separate.

## Conditions

Use a locked Rust test build on shared x86-64 Linux. Run each subscription
in isolation, serially within one shared runner slot. The committed
fixture specifies the synthetic input and sampling loops. Collect
host conditions and build and evidence digests with the samples. No
production ledger or credentials are used.

Apply [the fixture](fixtures/deferred-recovery-scan/probe.rs) by appending
its source to `apps/server/src/workers/tests.rs` in a disposable checkout
of the baseline. Select this one ignored test from the checkout root.

```sh
CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0 \
  mise exec -- cargo test --locked -p azami-server --lib \
  workers::tests::measure_deferred_recovery_scan -- \
  --exact --ignored --nocapture --test-threads=1
```

The experiment opens the Server's production subscription stream, publishes
a fresh observation snapshot for each generation, and renews the Worker
connection and ledger reader during the sample. It does not use the
network transport or execute a provider command. The admitted Task is
seeded with the durable `session_queue / deadline_expired` outcome
instead of reproducing the initial input delay. The fixture stops measuring
at schedule insertion, before the readiness check can reserve a successor,
and verifies that the target history has not grown. Each history size
uses its own SQLite file in tmpfs. A fresh Server registry is used for
each sample with the same underlying fixture; the repeated reconnects in
that sample retain the registry and open a new Worker subscription.

The kernel was Linux 7.3.6 on an x86-64 AMD Ryzen 9 9955HX guest with 32
logical CPUs and affinity 0–31. Rust was 1.100.1. The unoptimized test
binary had debug info and incremental compilation disabled. The run
used one shared runner slot. Another workload could use the other slot.
The one-minute load was 21.61 at sample start and 7.95 at the end.
No CPU-time or cross-machine comparison was attempted.

## Results

<a id="invalid-file-url"></a>

Collected 18 valid samples, two per cell. The test exited 0. All samples
started with the same durable proof and ended with the same target Event
count. Stop-on-observation times below exclude ledger creation. The first
attempt exited 101 before collecting samples because the file URL lacked
`mode=rwc`. The retry explicitly enabled file creation for the disposable
ledger.

| Completed registrations before target | Reconnect interval | Scheduled | Time to first entry or censor time (ms), in repeat order | p50 (ms) | p95 / p99 (ms) |
| ---: | --- | ---: | --- | ---: | ---: |
| 30 | None | 2/2 | 30, 21 | 25.5 | 30 / 30 |
| 30 | 2 s | 2/2 | 21, 21 | 21 | 21 / 21 |
| 30 | 15 s | 2/2 | 21, 21 | 21 | 21 / 21 |
| 300 | None | 2/2 | 9,111, 9,120 | 9,115.5 | 9,120 / 9,120 |
| 300 | 2 s | 0/2 | Censored at 6,008, 6,007 | — | — |
| 300 | 15 s | 2/2 | 9,131, 9,141 | 9,136 | 9,141 / 9,141 |
| 3,000 | None | 2/2 | 94,441, 94,241 | 94,341 | 94,441 / 94,441 |
| 3,000 | 2 s | 0/2 | Censored at 6,005, 6,006 | — | — |
| 3,000 | 15 s | 0/2 | Censored at 30,003, 30,004 | — | — |

The tails are descriptive nearest-rank values for two samples. The
uninterrupted repeats differed by 9 ms at 30 and 300 registrations and
200 ms at 3,000. The successful reconnect cohorts found the target in
the first generation, before their first scheduled reconnect. Every
censored sample opened all preregistered generations.

The target appears on pages 1, 10, and 94 at the three fixture sizes.
This matches the roughly one-second subscription scan cadence and
explains why fragmented time did not accumulate toward discovery.
A new subscription initializes the cursor at the beginning
(`apps/server/src/workers/registry.rs:379–418, 1217–1299` at the
baseline). The storage query starts with registration history
(`packages/storage/src/ledger/recovery.rs:119–157`). The subscription
inserts a schedule entry before checking the live binding
(`apps/server/src/workers/registry/recovery.rs:222–259`).

The reset follows from the code. Its wall-time threshold depends on
backend, history shape, load, and subscription progress. The fixture
reproduced a way to leave a Task without a visible retry time. It did
not establish why particular seats were affected in service. Discovery
is scoped to a Node. A recent deferred Task can sit later in that
Node's history than an older Task, while new Tasks whose first handoff
succeeds bypass deferred discovery. The test did not model a large
single Team, PostgreSQL contention, or the gaps between deployment
reconnects. In particular, a stable connection found the largest
fixture within about 94 seconds. A longer observed stall requires
measuring the actual scan depth or looking for other delays, including a
pending recovery check or slow ledger replay.

### Original evidence

- [Fixture](fixtures/deferred-recovery-scan/probe.rs), SHA-256
  `593fb8f88eae6b1ed3c2343cdce44089db6b7fbb3fb39c632f98222a7db32444`.
- [Sample journal](fixtures/deferred-recovery-scan/samples.txt), SHA-256
  `806a165865f02391a632cc405f1c127ef515b9bb830345f1ec62a0960b3122f6`.
  The journal preserves all sample lines. It omits build paths and
  process counters from the environment lines.
- Test binary SHA-256
  `64eb656bdd3752a198d8639bb671d4dab7ecdfe665d4cd1c0ce2e4b3462e9b7a`.
- Complete run logs include private checkout paths. The first-attempt log
  SHA-256 is `30f2012f2d9c698db8eccce3f8078fb84cacbb23e6b0136713dbbe3951c12e50`.
  The successful run log SHA-256 is
  `ad6aabe8cfa7163b3ae3c3e7c0b093dac9d4414729a06aff57f7a955fa1801d3`.
  [Request the originals from the maintainers](../README.md#raw-records-and-cleanup).

The two SQLite scratch directories, both verification worktrees, and
the dedicated build target were removed after collection. The private
run logs and the publishable journal were retained.

## Decision

**On hold.** The diagnosis reproduced the symptom with the stock code.
No product fix was evaluated.

Start from existing durable deferral and confirmed-non-submission
evidence, with rebound heads that still need a first offer. Feed those
identities into the existing recovery check so completed registrations
do not consume its page budget. Retain the projected eligibility checks
and the writer transaction's current binding check, confirmed no-input
proof and fenced successor reservation. Candidate discovery must have no
authority to send input.

Persisting per-delivery retry times would preserve the schedule across
Server restarts. Consider it if direct discovery still leaves a gap in
retry timing or visibility. It requires durable update rules for
rescheduling and terminal outcomes.

## Revisit conditions

Repeat the same fixture with direct lookup. Require both 3,000-history
samples to enter the schedule before a two-second reconnect. Separately
verify one fenced successor under concurrent completion and replay.
Cover a late deferral of an earlier registration, pending rebound heads,
a changed binding, and late Receipts. Measure actual scan depth and
progress during an incident before attributing a production stall to
this mechanism.
