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
The [open wait specification](../../../openspec/changes/wait-for-all-open-task-reports/specs/formation-cli/spec.md)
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
earlier. The two-Task fixture uses a single seat. The [recovery design](../../../openspec/changes/recover-deferred-deliveries/design.md)
permits one outstanding recovery item per Node. Letting a different
seat progress would change that contract and needs separate design and
verification. The normal Task stream is multiplexed separately and
does not pass through this recovery guard.

The exact milliseconds depend on scheduling and backing-store cost. The
seconds-scale timer settings are independent of those factors. The
sequential SQLite workload does not estimate production frequency or
tail latency. R27's Team-close notice budget was measured separately on
the installable candidate and is outside this develop revision.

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

The 36 s fixture used two Tasks for one seat. The source puts that wait
before all recovery queues on the Node, so even a different pane would
have to wait on this connection. The normal Task stream is separate.
The single Node slot also keeps the number of outstanding recovery
checks and offers in line with the current Worker receiver. Worker
`QueuedOffers` has one next-work slot shared by ordinary work and
recovery, a three-entry notice queue, and a single outstanding overflow
report. A Server-only change could move the delay into overflow or make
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
