+++
[[trials]]
date = "2026-12-21"
topic = "server"
trial_kind = "diagnosis"
title = "Measure fixed waits in Server delivery and report reads"
status = "On hold"
reason = "Four recovery intervals follow fixed timers. The five-second open report hold also accepts Reports from future Tasks by contract."
revisit_when = "Repeat the same SQLite fixtures with five samples per case after changing a wake or terminal-state condition."
anchor = "results"

[[trials]]
date = "2026-12-21"
topic = "server"
trial_kind = "latency"
title = "Compare recovery wakes using a shared Cargo build target"
status = "Stopped"
reason = "Both copied test executables had the same SHA-256. Warm-up stopped before the comparison cohorts."
revisit_when = "Repeat the same fixture with distinct build targets and verify both binary identity and test inventory before timing."
anchor = "stopped-shared-target-attempt"

[[trials]]
date = "2026-12-21"
topic = "server"
trial_kind = "latency"
title = "Warm the recovery wake comparison on macOS"
status = "Stopped"
reason = "The Linux comparison acquired its slot. The macOS contingency stopped during its first warm-up."
revisit_when = "Repeat the full paired SQLite workload on macOS if platform-dependent timing needs to be established."
anchor = "stopped-macos-warm-up"

[[trials]]
date = "2026-12-21"
topic = "server"
trial_kind = "latency"
title = "Wake eligible recovery and Message offers between scans"
status = "On hold"
reason = "The Ready result wake is retained. Review found a Worker capacity issue in accelerated notices and required one bounded, registration-ordered recovery scan."
revisit_when = "Recheck the recovery timings after preserving scan order and retest notices after adding Worker capacity accounting."
anchor = "linux-wake-comparison"

[[trials]]
date = "2026-12-21"
topic = "server"
trial_kind = "latency"
title = "Wake a committed first Message notice through the Worker"
status = "On hold"
reason = "Median write to provider input fell from 929.5 to 51.5 ms. The pacing change waits for Worker capacity accounting."
revisit_when = "Repeat the fixture after constraining notice offers to available Worker slots and confirm at least four pending notices do not cause capacity retries."
anchor = "first-message-through-the-worker"

[[trials]]
date = "2026-12-21"
topic = "server"
trial_kind = "latency"
title = "Start the first Message fixture through the Bun shim"
status = "Stopped"
reason = "The scripted provider did not accept warm-up input before the fixture deadline. No intervals were recorded."
revisit_when = "Run both arms with the actual Bun executable, which succeeded in the subsequent matched comparison."
anchor = "first-message-through-the-worker"
+++

## Preregistration

Use `fec9abf2042393861fa9999cafd064dfb8d4b0d2` and its real Server
routes and delivery stream with fresh in-memory SQLite databases and
simulated Workers on an isolated Linux checkout. Run under the shared
check slot. No live Ledger or service is involved.

Take five sequential observations per case. Report elapsed monotonic time
as the median and maximum. Keep incomplete attempts in the record. Flag
ordinary calls at or above 100 ms and background delivery delays that
cluster around a fixed interval. Record the two separately. Setup is
outside the measured intervals.

Measure Task creation while no Delivery acknowledgment is sent, first
deferred recovery check from stream polling, the next offer after its
Ready response, consecutive queued Message notices, and independent Task
reoffers behind an unresolved offer. For an open report reader, compare
the same read after the final Task disappears with and without the
requested hold. Use real timers. The backlog case uses the subscription's
normal recovery budget and a Worker lease long enough to observe it.

## Conditions

The build used Rust 1.100.1 in the test profile on a Linux x86-64 development
host with 32 logical CPUs and 55 GiB of RAM. Host-visible load averages during
build were 7.47, 6.61 and 8.26. The checks had the serialized heavy-work
slot. Each group ran sequentially. The SQLite database and loopback
listener were new for each replicate. Reoffer heartbeats kept the current
connection live without acknowledging the pending Delivery.
Host-visible one-minute load fell into the 2.38–3.37 range during the
reoffer samples. There was no second workload in the shared check slot.

The test overlay drives the Server delivery stream directly. Report
Prepare and Execute and recovery Ready use loopback HTTP. Task create
starts at the Server command handler with an authorized principal. These
are Server timings. The experiment excludes CLI startup, the provider,
production storage and client network latency. The hold and zero-hold
control alternate order. There is no candidate build in this diagnosis.

Apply [the test overlay](fixed-wait-survey/fixture.patch) to the baseline
in a disposable checkout. Set `FIXTURE_PATCH` to the downloaded overlay
and run:

```sh
git apply "$FIXTURE_PATCH"
cargo test --locked -p azami-server --lib fixed_wait_survey -- --nocapture --test-threads=1
```

Each output row prefixed with `WAIT` records one interval in milliseconds.
The first row per test can share the test runner heading.
The test executable SHA-256 was
`362c504d4c20c873fdf3643713ee718aa7ff521f4cfc068820f5c30382b9f55d`.

## Results

| Operation and boundary | p50 (ms) | Maximum (ms) | Source and protected behavior | Observable condition and estimated saving |
| --- | ---: | ---: | --- | --- |
| Next recovered Task offer after the first receives no response | 36,005.543 | 36,006.703 | `apps/server/src/workers/registry.rs:1973–1991,2127–2134` and `apps/server/src/workers.rs:912–920`. The stream holds later recovery work behind the unresolved offer for the default deadline plus the admission lease and grace. It protects input that may already be in progress. | Wake on a committed admission or outcome that settles the pending reoffer. This could save up to one second of polling. To avoid the entire 36 s for an unrelated recipient, first prove independent admission and preserve the original deadline for the unresolved offer. The 36 s is a ceiling for that design question. No saving is established for the same seat with unknown effects. |
| Empty open Report continuation, 5 s hold requested | 5,002.533 | 5,003.065 | `apps/server/src/workers/formation_entry.rs:2359–2362,2440–2485`. The open reader can receive Reports from Tasks issued during the hold. | A zero-Task snapshot is still eligible. No saving proposed for an active Team. |
| Deferred Task, first recovery check | 2,006.951 | 2,011.438 | `apps/server/src/workers/registry/recovery.rs:232–251` and `apps/server/src/workers/registry.rs:1950–1973,2154–2159`. Due time and scan cadence gate a read-only readiness check. | Wake when the candidate becomes due and the binding is still current. This avoids up to one scan interval, roughly one second here. |
| Second queued Message notice after the first offer | 1,001.209 | 1,004.875 | `apps/server/src/workers/registry/messages.rs:11–29,39–64`. An offer is followed by a one-second scan gate, even with previously discovered work. Reservation and binding checks protect against obsolete or duplicate offers. | An eligible, still-current candidate can be attempted on the next stream pull, with reservation revalidated. Up to about one second per queued notice in this lane. |
| Deferred Ready response to successor offer | 996.742 | 997.553 | `apps/server/src/workers/registry/recovery.rs:135–160,190–211` and `apps/server/src/workers/registry.rs:2154–2159`. The result slot carries a correlated, committed outcome. | Notify the same generation when that slot is ready. Up to one scan interval, about one second here. |
| First queued Message notice on a fresh stream | 3.389 | 3.766 | Same notice discovery and conditional reservation. The first scan is immediately eligible. | Baseline control. |
| Task create handler returns with no Delivery acknowledgment | 2.529 | 2.636 | `apps/server/src/run_commands.rs:748–821`. The handler commits and attempts to queue the offer. | Baseline control. |
| Empty open Report continuation, hold disabled | 1.875 | 2.691 | `apps/server/src/workers/formation_entry.rs:2440–2447`. The request returns the current snapshot. | Explicit no-hold control. |

All rows have five observations. At this sample size, nearest-rank p95
and p99 both equal the maximum. These tails are descriptive only.

See the [samples](fixed-wait-survey/samples.tsv) and
[SHA-256 checksums](fixed-wait-survey/SHA256SUMS).

The first probe for a deferred Task has two clocks. The candidate gets a
one-second due time when it is discovered. The scan has already armed
its separate one-second timer by then. When the first tick falls just
before the candidate becomes due, the stream waits for the next tick.
The reported sample spans subscription polling through the check offer,
and includes this double wait. After the Ready response the result is
already committed and retained. The response handler does not wake the
stream, so a separate scan tick usually delivers the successor.

The zero-Task report hold is a control for recognizing intentional waits.
The [open wait specification](../../../openspec/changes/archive/2026-12-29-wait-for-all-open-task-reports/specs/formation-cli/spec.md)
permits a newly assigned Task to supply the next Report. Canceling the
last Task cannot make this selector terminal. An ended Team or a
revoked report-reader placement is a different condition and was not
measured in this fixture. The open watch remains eligible when its Task count reaches zero.

### Other waits inspected

| Site | Reason and observable exit | Disposition |
| --- | --- | --- |
| `apps/server/src/workers/registry/cancellation.rs:9–27,68–88` | Separate one-second cancellation scan. A later offer can also be held by the in-flight check above both lanes. A current generation and a committed, eligible cancellation identify when there is work. | Source inspection only. The Message lane supplies the timed scan example. Cancellation timing was not measured. |
| `apps/server/src/workers/registry/recovery.rs:232–252,290–302` | The repeat probe backs off to 60 s when the prior outcome calls for it. An explicit change in readiness could advance the due probe. Preserve backoff when readiness has not changed. | Repeat probes were not sampled. The timed first probe has no prior outcome. |
| `apps/server/src/workers/registry.rs:2015–2028` | An inactive Event version holds reservation retries until the supported version is known. | A compatibility boundary, outside the healthy single-version fixture. |
| `apps/server/src/lib.rs:269–284,781–835` | The replacement drain waits for outstanding admitted work, with a two-second cap. It can return early when the admission lock clears. | Lifecycle-only. See the [Server replacement drain record](server-replacement-drain.md). |
| `apps/server/src/lib.rs:289–334` and `packages/storage/src/ledger/event_registry.rs:507` | Reader renewal, Report retention and Message cleanup use background timers. They can compete for resources, but the ordinary RPC does not wait for the timer to tick. | No caller delay attributed. |
| `packages/storage/src/sqlite.rs:170–185,253–259` | Startup lock waiting is bounded separately. The request used here is outside migration. | See the [SQLite contention record](sqlite-startup-deadline-under-contention.md). |
| `apps/server/src/workers/registry.rs:2179–2187` | Live subscription waits for a queued offer or the Worker lease to change or expire. | Intentional streaming wait. The already-queued Task create control measures the caller boundary. |

The recovery-stream observations concern the legacy notice and fenced
reoffer paths on this revision. A receipt, an offer entering the stream,
and a provider starting to consume a turn are different boundaries.
This trial stops at the offer.

## Decision

Keep the report hold for an open Team. Investigate the fixed recovery
waits in order of impact on a recovering Worker. For the first reoffer,
a deadline still bounds delivery with unknown effects. A committed
disposition, or independently provable recipient readiness with the same
reservation and lease guarantees, can make a different offer eligible
earlier. The two-Task fixture uses a single seat. The [recovery design](../../../openspec/changes/archive/2026-12-27-recover-deferred-deliveries/design.md)
permits one outstanding recovery item per Node. Letting a different
seat progress would change that contract and needs separate design and
verification. The normal Task stream is multiplexed separately and
does not pass through this recovery guard.

The exact milliseconds depend on scheduling and backing-store cost. The
seconds-scale timer settings are independent of those factors. The
sequential SQLite workload does not estimate production frequency or
tail latency. The [R27 Team close study](team-close-notice-wait.md)
measures the advance notice wait separately, including the interval
between Worker handshake and resubscription.

## Revisit conditions

When changing a recovery wake or terminal condition, repeat the same
five-sample SQLite fixtures with a matching A/A run first. Compare elapsed
times and identities at the same boundaries. Require no extra offers,
no change to authorization or generation checks, and preservation of
bounded handling when the previous Delivery's outcome is unknown. For
the follow-up on terminal report readers, test an observed terminal
Team or lost placement during an active hold, and keep the new-Task
Report case in an open Team.

The shared-slot run completed all three fixture tests and all 40 samples
with exit 0. The fixture listeners and databases were released on exit,
and the disposable checkout was removed. The build cache was retained.

## Preregistered wake comparison

Compare the parent of the wake change and the wake change using the same
[fixture overlay](fixed-wait-survey/fixture.patch) and
`fixed_wait_survey_deferred_and_notices` filter. Run two baseline cohorts
for A/A, then two pairs in baseline/candidate and candidate/baseline
order. Each cohort contains five fresh SQLite fixtures. Use one shared
Linux check slot and serial runs. Measure first CheckRecovery,
Ready reply to successor, the gap between queued Message notices,
and the existing Task-create and first-notice controls. The first
check keeps its one-second due time, with the extra scan tick removed.
For the other two intervals the candidate median should be below 100 ms.
For adoption, improvements must exceed the baseline variation and the
fixture must retain correct offer identities and actions. Keep failed
or incomplete cohorts and record their causes separately. No service or
production data is involved.

## Follow-up design for the unresolved offer

The 36 s fixture used two Tasks for one seat. The scheduler
(`apps/server/src/workers/registry.rs:1977–2000`) puts that wait before
all recovery queues on the Node, so a different pane would still wait on
this connection. The normal Task stream is separate.
The single Node slot also keeps the number of outstanding recovery
checks and offers in line with the current Worker receiver. Worker
`QueuedOffers` (`apps/worker/src/connection.rs:1276–1302`) has one next-work
slot shared by ordinary work and recovery, a three-entry notice queue,
and a single outstanding overflow report. A Server-only change could move the delay into overflow or make
one busy pane prevent the Worker from reading another pane again.

A future design could track an unresolved offer by physical pane within
a Node. Team or Member identity is too narrow: one pane can contain
seats from multiple Teams. Store the generation, session, binding
revision and exact Delivery identity with the slot. A new generation or
a changed binding fences the old slot. This does not establish what
happened to the prior input. The existing durable intent/admission fence,
late-evidence correlation and same-pane ordering remain necessary.

Separate tracking of already-emitted offers from capacity to receive
new work. Before letting a second pane advance, verify that the Worker
can actually accept its work without violating the Node-wide bound on
pending work and the shared overflow-report limit. Keep a single
bounded Worker intake and fair scheduling unless measurement shows it
needs to change. Do not grant additional input concurrency from a
Server-side timer. On disconnect, recover from the same Ledger evidence
and reauthorize each offer.

Verify with distinct panes on one genuine Worker connection: A produces
no outcome, B progresses, a second Task for A stays held, and late
evidence only settles A's original Delivery. Also exercise two Teams
sharing a pane, replacement during the wait, and the Worker at capacity.
The 36 s upper bound remains in place for ambiguous input on its own
pane. This follow-up has no implementation or timing claim.

### Stopped shared-target attempt

Cargo reported the second build fresh after switching checkouts while
reusing one build target. Both copied test executables had SHA-256
`b8ca3b93b2fd7dd60172ea11d797f055e3d49e5e7645ac5086ecf05a2ee5fa92`.
Timing stopped before A/A or A/B. The
[partial warm-up samples](fixed-wait-survey/wake-invalid-samples.tsv) are
kept separately and excluded from A/A and A/B. The retry builds the
candidate in its own target and checks the executable hash and the
presence of its new correctness test before timing.

### Verification before the comparison

The first macOS Server suite found that a newly deferred Task could
overtake an older one when both were due. The older Task had a longer
backoff reconstructed from a recorded recovery outcome. The final
scheduler retains discovery order among eligible first checks while a
younger Task can still run if the older one is not due. The complete
macOS Server suite then passed 111 tests, with 16 PostgreSQL tests
ignored. The new cancellation test also passed.

While the Linux check is queued, the same comparison may run on macOS
with its own distinct targets and A/A samples. Compare only arms on the
same machine. Retain the first completed comparison with its conditions
and preserve any partial or additional cohorts separately.

### Stopped macOS warm-up

The Apple Silicon contingency built two distinct test executables, then
retained [16 baseline warm-up intervals](fixed-wait-survey/wake-macos-warmup.tsv).
The Linux comparison acquired its slot and started producing valid
samples, so the macOS warm-up was stopped before the first cohort
completed. It supplies no A/A or A/B results. Its baseline test binary
SHA-256 was
`0a4c8cff69b44a4c07d6a2fe641a27248c5f7a2027989da4a8d3b1106adf2a33`
and the candidate test binary SHA-256 was
`3fb0cfec1f1341ffffa9c70f478b3a5deed97d7833e01ebaf09e95a900cdb965`.

### Linux wake comparison

Baseline `285da01e803230fc42195d3c01e144125cdea16b` and candidate
`76a780364a5ee9f0e22ee9a3ed4e4fe624ab32b9` used the same test overlay on
Linux x86-64 with 32 logical CPUs and Rust 1.100.1. The test executable
SHA-256 values were
`b8ca3b93b2fd7dd60172ea11d797f055e3d49e5e7645ac5086ecf05a2ee5fa92`
and
`e7c22773c5337034d353cfd64c693de21ee48d5d1b0ea685cffd73cf32b98c74`.
Only the candidate contained the new cancellation test.

The timing command selected
`fixed_wait_survey_deferred_and_notices --nocapture --test-threads=1`
on each test executable. Each cohort had five fresh SQLite fixtures.
Warm-ups are present in the [raw intervals](fixed-wait-survey/wake-linux-samples.tsv)
and excluded from comparisons. Two A/A cohorts establish baseline spread.
The two A/B pairs alternate order. Each arm has ten observations per
entry point. At ten samples, the descriptive nearest-rank p95 and p99
are the maximum.

Active one-minute load ranged from 2.90 to 8.18. The comparison held one
shared check slot on the two-slot host. The comparison cohorts completed
all eight fixture invocations including warm-ups.

| Interval | A/A p50 by cohort (ms) | Baseline p50 / max (ms) | Candidate p50 / max (ms) |
| --- | ---: | ---: | ---: |
| Deferred Task first check | 2006.519 / 2006.604 | 2007.006 / 2007.768 | 1004.283 / 1005.064 |
| Ready response to successor offer | 997.240 / 996.624 | 996.029 / 998.689 | 0.000 / 0.000 |
| Second queued Message notice | 1002.143 / 1002.349 | 1002.438 / 1016.654 | 1.816 / 2.027 |
| First Message notice | 3.405 / 3.353 | 3.749 / 6.676 | 3.573 / 4.636 |
| Task creation without acknowledgment | 2.995 / 2.900 | 3.025 / 4.060 | 2.819 / 3.531 |

All three gains exceed the A/A spread. The first check keeps its required
one-second due time. The other two measurements meet the preregistered
100 ms target. The Linux and macOS Server suites both passed 111 tests
with 16 PostgreSQL tests ignored.

The Ready measurement is zero when the offer is available at or before
completion of the Ready response. The harness reports elapsed time from
the reply and floors earlier offers at zero. The offer still follows
the committed recovery outcome. The first readiness check retains its
one-second due time and reads the current Ledger candidate before
checking its route. Message offers are drained from a scan result, with
the existing authorization, attempt and placement checks for each
reservation. The scan remains the fallback for work discovered later.

These are Server timings from a small isolated SQLite workload. They do
not estimate the production Ledger replay cost or provider turn latency.
The unresolved-offer gate and deadline are outside this comparison.

## Preregistered first Message comparison

Use the end-to-end Worker survey fixture from `6a711055` on both arms
with distinct builds. Measure Message write to provider input and
notice registration to reservation. Use fresh SQLite Ledgers and the
same real Server and Worker, loopback HTTP, Herdr and scripted provider.
No model calls or production service are involved. Each arm gets the
fixture's warm-up and ten recorded samples, alternating its existing
pane-event and quiet cases. Compare the same arm boundaries and report
the median and maximum. Keep the fixture's exact input assertions.
Target a median below 100 ms between registration and reservation
while preserving periodic recovery and the existing reservation checks.

### First Message through the Worker

Use the [Worker survey appendix](fixed-wait-survey/first-message-fixture.patch)
from `6a711055`. Append its added test to the current end of
`apps/azami/tests/shared_entry_compat.rs` in each disposable checkout.
The original line offset predates the intervening tests. Use the actual
Bun executable from `mise exec -- which bun` for `AZ_SURVEY_BUN`.
Both arms reached `worker_wait_survey` with the same scripted provider
and ten recorded fresh SQLite Ledgers after one warm-up. The first
baseline attempt used the shell shim, and the provider did not accept
the warm-up input before the fixture deadline. It recorded no interval.
The successful retry used the actual Bun 1.5.0 executable in both arms.

macOS arm64, 18 logical CPUs, Rust 1.100.1, test profile and the shared
check slot. Co-located system load during the successful cohorts was not
recorded. The baseline was `974eb2d21` and the candidate was `b12934a5b`.
Executable hashes were
`8efb8dbe44ab4840b77c9bd7a7eba19af7eb28125b5584ff59b01b9a9c53ab8e`
and
`4418481dab906e170dc59b913e5486bb510dc996b32423f306efbc2ae6508b75`.

| Interval | Baseline p50 / max (ms) | Candidate p50 / max (ms) |
| --- | ---: | ---: |
| Message write to provider input | 929.5 / 946 | 51.5 / 94 |
| Notice registration to reservation | 887.5 / 902 | 4.5 / 11 |

The baseline ranges were 893–946 ms to input and 826–902 ms from
registration to reservation. The measured gains exceed those ranges.
At ten samples the descriptive nearest-rank p95 and p99 equal the
maximum. The [baseline](fixed-wait-survey/first-message-before.jsonl)
and [candidate](fixed-wait-survey/first-message-after.jsonl) journals
include warm-up samples, excluded from the table. Reproduce with the
same filter and fixture in both isolated worktrees:

```sh
AZ_SURVEY_BUN="$(mise exec -- which bun)" mise exec -- cargo test --locked -p azami \
  --test shared_entry_compat worker_wait_survey -- --exact --nocapture
```

The successful submit signals the recipient's current connection after
the Ledger write returns. Waking discovery neither reserves a notice nor
authorizes input. The same reservation path checks the generation,
binding, attempt and notice deadline. An absent subscription, lost wake
or uncertain commit still has durable periodic discovery. On the retained
Ledger branch the wake is attached to the legacy pending notice on the
success path. The direct-delivery path already pushes after the write.

## Review disposition

The recovery candidate now uses the first-check deadline to wake normal
discovery. The scanner selects both initial checks and retries through
the same registration-ordered pages. When the cursor is already at an
empty tail, a due first check can wrap to one page at the start. A page
still examines at most 32 registrations and replays each Team once.
The previous per-Delivery recheck has been removed.

The Message timings above remain evidence for that measured revision.
The candidate restores the earlier Message scan interval, including
the first Message after commit. The current Worker queue has three
pending notice slots. Sending all discovered notices on consecutive
stream pulls can exceed those slots while a Task input occupies the
Worker, causing a capacity deferral and retry delay. Shortening the
interval requires accounting for actual Worker slots and returning
them when the existing receipt or verified non-input outcome allows
another notice. A full Worker, including at least four pending notices
during Task input, is a separate acceptance fixture for that change.

The Ready-only candidate on the retained Ledger base is `295f0da3b`.
It signals a committed successor on the original generation's watch.
The other recovery changes are separate. The measurements in the
previous sections belong to their recorded commits.
