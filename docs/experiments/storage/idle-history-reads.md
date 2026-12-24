+++
[[trials]]
date = "2026-12-16"
topic = "storage"
trial_kind = "cpu"
title = "Attribute idle PostgreSQL reads and CPU by Server loop"
status = "On hold"
reason = "Completed Delivery registrations drove steady full-Team replays. Page-local restoration was adopted in the separate follow-up. Terminal-history filtering remains open."
anchor = "results"
revisit_when = "Measure residual restoration after the adopted page reuse before considering terminal-registration filtering."

[[trials]]
date = "2026-12-16"
topic = "storage"
trial_kind = "cpu"
title = "Seed the initial idle Delivery history fixture"
status = "Stopped"
reason = "The domain rejected a standalone seat change without a seating batch header, before measurement."
anchor = "stopped-fixture"
revisit_when = "Use a validated seating batch with shared command identity before collecting the idle samples."
+++

# Idle PostgreSQL history reads by Server loop

> Historical fixture source at `0f062f052`: [`docs/experiments/storage/fixtures/idle-history`](https://github.com/Miraius-LLC/azami/tree/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/storage/fixtures/idle-history).

## Preregistration

Use disposable PostgreSQL 19 and release builds of `df164d9f` and
`f83582b4` (before batch 25). Seed one 11,700-Event Team with synthetic
Progress and known terminal Delivery/cancellation registrations indexed
to three enrolled Workers. Leave a separate open Task without reports
for the held reader. Verify full replay, stable observed Worker bindings
and no dispatched Delivery during the idle window.

Measure Server-only, three connected Workers, and those Workers plus one
held `task wait`. Compare the Workers cohort with no historical
registrations and with double the Event history while keeping the
historical registration counts fixed. Compare the same active Workers
cohort before batch 25. Observe for 36 seconds after setup and readiness.
After each applicable idle sample, time serial Team status and Task list
against the same fixture. Foreground commands run outside the idle
count window.

The primary 11,700-Event cohort reproduced the order of magnitude of
ingress and foreground tails. Register one exploratory sensitivity
cell before collecting it. Keep 11,700 Events and three Workers and
increase terminal ordinary registrations to 64 per Node (two complete
candidate pages). Keep the four cancellation registrations per Node.
This tests foreground contention at the same history size with more
registrations. The production registration count is unknown.

Attribute SQLx statements and returned rows to entry spans. Compute
PostgreSQL DataRow bytes for the full Event projection from its typed
columns. Capture aggregate DB-to-Server TCP payload and DataRow counts
through an isolated loopback relay. Count per-loop CPU from thread CPU
across async polls, excluding time asleep or awaiting a database reply.
Compare with process CPU over the same interval. The relay, allocator
and fixture can contribute residual overhead. Keep those boundaries
distinct and preserve sparse periodic observations and failed attempts.

Compare the measured order of magnitude with the supplied deployment
counters. Do not inspect or change the live Server. All retained raw
outputs use synthetic or numeric records. Keep originals, hashes and
decisions together.

## Conditions

A current-thread release test drives a real Server, PostgreSQL 19 and
three authenticated Worker Delivery streams. The fixture uses loopback
HTTP and a PostgreSQL TCP relay with SSL disabled. Each run uses a new
database and the same shared macOS host. The synthetic Events were
appended through the existing Event encoder after validating domain
replay. The direct seed connection bypasses the relay. The original
source build and a stopped fixture startup are retained separately.

### Stopped fixture

The initial seed attempt failed domain replay because a fixture seat
change lacked a seating batch header. It produced no samples. The
corrected seed uses the existing header and shared Command ID format.

Each Worker owns a seat in the same Team and has 24 terminal ordinary
registrations, including four Tasks with terminal cancellation notices.
The other Events are mostly synthetic Progress on a separate Task.
The clean control uses three live streams and a Team with the same
Event count but zero historical registrations. The double-history
cohort increases Event count while keeping the registrations fixed.
The held-wait cohort keeps three streams and waits for an open Task
without Reports. The test fixture heartbeats once per second per
connected Worker.

SQL rates count SQLx events and returned rows, including query rows from
control logic. Protocol-only operations such as an implicit BEGIN have no
SQLx log. Event bytes include the full PostgreSQL DataRow framing for
the measured Event projection. Total wire bytes come from the relay.
The difference includes other SQL, protocol framing and in-flight
requests at the sampling boundary. Loop CPU measures execution within
polled futures. The process counter includes the runtime and fixture
client work. This fixture has one reactor thread and should not be
extrapolated linearly to a two-core production Server.

## Source trace

- **Deferred Delivery.**
  [Storage recovery](../../../packages/storage/src/ledger/recovery.rs#L69)
  selects up to 32 registration identities for one Node after its cursor.
  It reconstructs the entire Team for **each registration** before checking
  current recovery eligibility. An empty page resets the cursor to zero.
  A later pass tries the same page again even when every candidate on it
  is terminal. The
  [Worker loop](../../../apps/server/src/workers/registry/recovery.rs#L225)
  invokes this scan each eligible iteration. The
  [ordinary scan timer / observation wakeup](../../../apps/server/src/workers/registry.rs#L1294)
  typically bounds idle iterations to about one per second. Observations
  can wake it earlier. Candidate retry backoff is applied after
  projection and therefore limits rechecking actions without saving
  the candidate reads.
- **Task cancellation notices.**
  [Storage cancellation](../../../packages/storage/src/ledger/cancellation.rs#L94)
  has the same per-registration history rebuild and empty-page reset.
  [The Worker cancellation loop](../../../apps/server/src/workers/registry/cancellation.rs#L9)
  uses a one-second interval before attempting it again. Resolved
  registrations remain in candidate SQL and are filtered after replay.
- **Ordinary fenced reoffer.**
  [The ordinary scan](../../../packages/storage/src/ledger.rs#L1672)
  compares a snapshot watermark against its previous cursor. With no new
  registration/reservation Events it avoids history replay. Eligible
  changed Teams replay once per Team in that scan. The first recovery
  pass after a connection can be heavier than the steady window.
- **Message notice scan and Server maintenance.** The
  [Worker Message scan](../../../apps/server/src/workers/registry/messages.rs#L7)
  polls at most once per second on an eligible path.
  [Its storage query](../../../packages/storage/src/ledger/message_notices.rs#L347)
  selects only pending notices and replays per selected notice, so many
  pending notices can produce similar amplification. The
  [30-second sweep](../../../apps/server/src/lib.rs#L329) also replays
  pending Teams, grouped by Team, while holding the writer
  ([sweep](../../../packages/storage/src/ledger/message_notices.rs#L266)).
  This terminal-registration fixture has no pending Message notices.
  The 10-second reader renewal updates its lease
  ([reader lease](../../../packages/storage/src/ledger/event_registry.rs#L382)).
  The 60-second
  [report cleanup](../../../apps/server/src/lib.rs#L317) operates on report
  bodies, outside the 36-second observation when the Server is newly started.
- **Held Task wait.** Each held batch reads and authorizes its page at
  entry, then waits for up to five seconds for a matching Report or
  shutdown. Matching commits trigger a fresh read. The next CLI request
  rechecks the page after a quiet expiration. The hold releases the
  database transaction between reads
  ([Server wait](../../../apps/server/src/workers/formation_entry.rs#L1196),
  [authorized batch snapshot](../../../packages/application/src/run_reads.rs#L641)).

For fixed registration counts the Event bytes and replay work per
candidate are linear in history length. If the registration count grows
with that history, a sweep scales as the product of both counts. Each
page is bounded, so page rollover can change the number of replays per
second. Treat the byte rate separately from bytes per completed replay.

## Results

The primary traces, per-loop summary, fixture build identities and
original SHA-256 values are in the
[evidence directory](fixtures/idle-history/evidence/).

| Cohort | Logged SQL/s | Returned wire rows/s | DB ingress MiB/s | Fixture process CPU ms/s |
| --- | ---: | ---: | ---: | ---: |
| Server only, 11,700 Events | 0.92 | 0.28 | <0.001 | 0.13 |
| Three Workers, zero historical registrations | 25.53 | 6.19 | 0.001 | 3.01 |
| Three Workers, terminal registrations | 59.04 | 442,432 | 141.65 | 560.05 |
| Three Workers and one held Task wait | 61.80 | 461,530 | 147.77 | 583.94 |
| Three Workers, 23,400 Events | 45.03 | 654,911 | 210.08 | 852.27 |
| Three Workers, before batch 25 | 59.66 | 449,450 | 143.90 | 562.58 |
| Three Workers, 64 terminal registrations each | 82.01 | 709,179 | 228.57 | 902.84 |

Breakdown of the steady three-Worker case with 11,700 Events and terminal
registrations. The per-loop byte column measures the Event DataRows
only. The aggregate table includes all PostgreSQL traffic.

| Loop | Logged SQL/s | Returned SQL rows/s | History replays/s | Event DataRow MiB/s | Loop CPU ms/s |
| --- | ---: | ---: | ---: | ---: | ---: |
| Deferred Delivery | 40.05 | 401,628 | 34.32 | 128.59 | 501.74 |
| Task cancellation | 6.72 | 40,293 | 3.44 | 12.90 | 50.80 |
| Ordinary fenced reoffer | 5.78 | 2.89 | 0 | 0 | 0.40 |
| Worker Message notice scan | 2.83 | 0 | 0 | 0 | 0.17 |
| Server Message sweep | 0.25 | 0.06 | 0 | 0 | 0.01 |
| Reader renewal | 0.50 | 0.17 | 0 | 0 | 0.03 |
| Heartbeat handler | 0 at handler boundary | 0 | 0 | 0 | 0.33 |
| Unattributed SQL | 2.92 | 2.92 | 0 | 0 | — |

Deferred recovery and cancellation explain 141.49 MiB/s of the relay's
141.65 MiB/s and about 553 ms/s of loop CPU. The measured worker traffic
is of the same order as the operator's whole-Server ingress, roughly
95.6 MiB/s. The zero-registration control leaves the same size of Team
history and Worker count without the large replay load.

The held Task wait made seven full-history reads in 36 seconds. Its
SQL was outside the probe's labeled Server span, but these are the only
unattributed Event reads and correspond one-for-one with the seven
completed held RPCs. The wait-only increment is 21 logged statements,
about 2,275 Event rows/s, 0.73 MiB/s and 3.93 ms/s in the outer RPC CPU
counter. The three Worker scans still dominate that cohort. Variation
in the Worker scan cadence also contributes to the difference between
the two aggregate rows.

At 23,400 Events, one history grew from 3,928,236 to 7,871,136 DataRow
bytes, a 2.00-fold increase. Deferred CPU per replay was approximately
14.6 → 30.3 ms. The sustained replay rate fell from 34.3 to 25.4/s,
so total ingress increased 1.48-fold and process CPU 1.52-fold.
These are two serial cohorts on a shared machine, with matched Event
shape and registration count.

The before-batch-25 run reproduced the same mechanism. Deferred and
cancellation replay account for 131.31 and 12.49 MiB/s, respectively.
The Worker scan and candidate-reader source is identical across the
two pins. The new read snapshots affect foreground status entry.

### Foreground latency

Ten serial calls per operation followed the idle observation in these
cases. The held reader was stopped before its foreground calls. Entries
are median / max in ms, followed by the number of calls at or above
400 ms in parentheses.

| Cohort | Team status | Task list |
| --- | ---: | ---: |
| Three Workers, zero historical registrations | 58 / 61 (0) | 54 / 56 (0) |
| Three Workers, terminal registrations | 68 / 583 (1) | 65 / 755 (2) |
| Three Workers, 23,400 Events | 741 / 1,297 (8) | 650 / 1,378 (9) |
| Three Workers, before batch 25 | 66 / 511 (2) | 62 / 412 (1) |
| Three Workers, 64 terminal registrations each | 474 / 571 (6) | 283 / 988 (2) |

History replay reproduced the production-scale 0.4–0.6 second tail at
11,700 Events. Its median in this fixture remained below 0.1 seconds.
The double-history screen shifted the median as well. The denser
11,700-Event screen put the Team status median at 474 ms with
228.57 MiB/s of database ingress, more than twice the supplied
production ingress. These comparisons isolate a contention source
while leaving the contribution of other production traffic, pane
activity and runtime placement unmeasured.

## Decision

The deferred scanner is the main repeat reader in the populated fixture.
The cancellation scanner produces the same pattern at a smaller scale.
The database-link sensitivity in the previous trial does not establish
the live deployment's main latency source. Replaying terminal history is
a sufficient source of ingress at the supplied production scale. The
fixture does not establish exactly which live PostgreSQL connections
carried the 112 GiB.

1. **Replay each Team once per candidate page.** Share a projection
   locally across deferred and cancellation candidates in one read
   transaction. Retain the source row order and any unreadable-Team
   distinction. Continue validating reservations and successor
   creation against durable authority at the write. Estimate 25–45
   changed Rust lines across the two scanners and their helper.
   At fixed scan rates, the fixture's pages go from 24 and 4 full
   replays to 1 each, giving roughly 9 MiB/s of replay instead of
   141 MiB/s. A fresh run is needed because lighter scans can complete
   more pages per second. This can reuse the existing page snapshot and
   leaves no cache or new state across iterations.
2. **Exclude provably terminal ordinary Task registrations at the SQL
   boundary if the remaining scans still matter.** Apply an existing
   Ledger predicate only to known original registrations with a matching
   later terminal Task Event. Leave variants without that proof,
   cancellation notices and unresolved input eligible. Estimate 15–30
   changed Rust/SQL lines. This would remove all 24 ordinary registrations
   per Node in the fixture. After proposal 1 the incremental gain is up
   to one deferred history per nonempty page, about 5–6 MiB/s at the
   measured rate. Prove late recovery, successor discovery and legacy
   projection behavior before widening the predicate.

An empty cursor still has to permit retry of genuinely outstanding
Deliveries. Keeping the highest sequence forever would lose that revisit
behavior. The proposed changes preserve the current cursor policy.

### 2026-12-16 follow-up

Proposal 1 was implemented and adopted in the
[page restoration trial](restore-team-once.md#decision). Proposal 2
remains open. This record preserves the diagnosis and original baseline.

## Revisit conditions

Measure the residual history restorations after page reuse. If they
still justify terminal-registration filtering, use the same fixtures
to verify eligibility for late or previously unresolved Deliveries.

Both instrumented release builds, seven final PostgreSQL cohorts,
Markdown links, shell syntax, generated indexes, and evidence SHA-256
checks passed. The first invalid seed is retained as a stopped attempt.
The workspace-wide check was outside this research run.
