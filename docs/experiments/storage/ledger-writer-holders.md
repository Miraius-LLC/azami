+++
date = "2026-12-20"
topic = "storage"
trial_kind = "diagnosis"
title = "Identify long PostgreSQL Ledger writer holders"
status = "On hold"
reason = "Live-notice reconciliation held the writer longest in all four synthetic cohorts. Production holder attribution remains open."
revisit_when = "Use a tagged writer-hold event to identify the live holder. If it is notice reconciliation, compare Team-bounded sweeps against the same eight-Team PostgreSQL 19 workload and verify notice progress and outcomes."
+++

# PostgreSQL Ledger writer holders

## Preregistration

Run the unchanged storage implementation at `7969851f` against a
disposable PostgreSQL 19 cluster in a private network namespace. Use
readable test Events and production storage APIs. Use eight Teams with
two verified seat bindings per Team. Seed each Team to exactly 256 or
3,000 Events, mostly historical Progress Events on one open Task.
Create one or eight pending Message notices per Team through normal
reservation and submission. Use fresh databases for each cohort and
check that every seeded history replays.

Measure three recurring writer paths. Sweep reconciles live pending
notices across Teams. Offer reserves one Message Delivery using a fresh
Worker generation. Report appends one Progress Event and its body for
a bound Member. Rotate their order each round. Exclude the first round
as warm-up and retain ten samples per operation per cohort. Repeat the
3,000-Event/eight-notice cohort twice for A/A. Use 256 Events/eight
notices and 3,000 Events/one notice as size controls. An offer and a
report add one Event each round to separate Teams. Verify those Event
count changes and the unchanged pending count after the round series.
After each sequence, move the synthetic notice deadlines into the past
and take one separate expiry sweep sample. Verify that it marks all
fixture notices expired. This single sample per cohort is a control.

Mark each storage call in the PostgreSQL log and validate that it
contains one lock acquisition and one completed transaction from the
same backend. The primary metric is time from the lock grant statement's
completion to completed COMMIT or ROLLBACK. Also record acquisition
statement duration, COMMIT duration, and storage-call wall time. Keep
the logger, durability options, build profile and runner fixed across
cohorts. Hold both shared FIFO slots, record host load, and exclude
setup failures or samples whose transaction cannot be matched. These
are storage measurements. The sweep call does not include the Server's
two-second cancellation wrapper. No candidate build is being assessed.

The earlier [burst](message-write-burst.md) measured blocked callers.
The [eight-seat record](ledger-lock-contention.md) measured a single
long-history Team and one sweep sample. This trial measures repeated
holds across multiple Teams and compares the current writer entries
directly. No production Server or Ledger will be used.

## Conditions

The first attempt stopped during fixture setup. The baseline rejects
a seeded Report Event without its versioned body metadata. The retry
adds a synthetic body using the existing `ReportContent` path. The
first attempt produced zero measured calls and released both FIFO slots
and its disposable database.

The retry ran on a Linux x86-64 KVM development VM with 32 logical
CPUs (AMD Ryzen 9 9955HX host model) and ext4 storage. The test binary
used Rust and Cargo 1.100.1, the unoptimized test profile, no debuginfo
and no incremental build. Its SHA-256 is
`c85d6d3ab4415eec71955886659442b3ed20cec7cd79b4890437d959699bb97e`.
PostgreSQL 19.0 used the fixture container's loopback, with `fsync`,
`synchronous_commit` and `full_page_writes` enabled. No CPU was pinned.
The second FIFO slot entered 52 seconds after the first. Both slots
remained with the trial until the run ended, and no off-queue workload
isolation was attempted. The 1-, 5- and 15-minute host load averages
were 9.53, 20.96 and 23.67 at setup start (15:20:12 JST) and 12.01,
19.83 and 23.13 at run end (15:21:03 JST). The four cohort start
load1 values ranged from 8.83 to 13.72.

Each cohort seeded a fresh database, verified the opening Event counts
and replay, and kept the notice count constant until the expiry control.
The probe used the real prepared Report storage admission path with a
fixture callback verifying the seat and no owned-attachment gate.
Reservation and Report validation assert one committed change per call.
The probe uses local live-state callbacks and omits network transport.

### Writer entry points in the baseline

The PostgreSQL writer opens a READ COMMITTED transaction and takes the
same transaction-scoped advisory lock for all Teams on that database
(`packages/storage/src/ledger.rs:162`, `packages/storage/src/postgres.rs:494`).
The lock releases at the database's transaction end. The inventory
covers all production call sites of that acquisition, including the
direct migration call, at `7969851f`. Replaying or scanning history
means the cost can grow with the amount of data read and decoded.

| Entry and baseline location | Work while holding the lock | Growth or dependency |
| --- | --- | --- |
| `ledger.rs:3132` `append_command_with_admission` | Lookup and deduplicate a command, admit its proof if present, replay Team state, validate and append Events, bodies and command ranges. Task issue can register and reserve a Delivery. Task close can record unknown input for unresolved expired admissions. Handles the shared regular append requests, including Worker evidence, Task and Report writes and seating operations. | Selected Team history, proof discovery scope, batch size and unresolved Deliveries. Some prepared Results and seating writes wait for a local commit or observation gate inside the transaction. |
| `ledger.rs:1118` `append_enrolled_create` | Revalidate enrollment, existing command and prospective occupancy, await live seat confirmation, append the start and seating batch, and optionally register a coordinator guide. | Target seats and relevant existing histories; local observation and commit gates. |
| `ledger.rs:1379` `read_role_add_intent` | Verify the current role actor and exact recorded role-add command. | Team history and the recorded batch. |
| `ledger.rs:1536` `with_member_credential_snapshot` | Check enrolled Worker, Team watermark and seat placement and execute the fenced credential callback. | Selected Team and placement reads; in-process callback. |
| `ledger.rs:1614` `append_worker_deferral_with_credential` | Check Worker and Delivery, load history, validate evidence and append the deferral. | Selected Team history and Delivery state; local admission check. |
| `ledger.rs:1748` `append_delivery_input_with_credential` | Check Worker and Delivery, resolve the input context and admission policy, append the admission and reference or return the existing one. | Selected Team history. Node generation and permit checks are in process. |
| `ledger.rs:2058` `delivery_retirement_ready` | Scan distinct Teams with offers for the Node, replay each to audit a paused generation, then confirm the pause. | Number and combined histories of matching Teams; short-circuits on a blocker. |
| `ledger.rs:2130` `reserve_delivery_reoffer` | Authenticate and check the Event gate, replay the original Team, verify unchanged assignment and destination, replace the generation fence. | One Team history per reservation; aggregate work grows with eligible Deliveries. |
| `ledger/member_entry.rs:185` `with_member_entry_task_targets` | In WriterFence mode, verify Worker placements and resolve Task targets, then issue/check the requested proof. | Candidate Team histories and Task selector count. ReadSnapshot mode uses a read transaction. |
| `ledger/member_entry.rs:527` `read_member_entry_history` | In WriterFence mode, check the verified seat and optional proof against the requested history. | Selected Team history. Without WriterFence it runs in a read snapshot. |
| `ledger/member_entry.rs:611` `with_member_command_reconciliation` | Authenticate, look up the recorded command, replay its history, validate caller and committed range. | Selected Team history if a command exists. |
| `ledger/messages.rs:675` `prepare_entry_message` | Validate Worker and sender placement, resolve recipient or audience, reserve Command ID, issue proof. Direct fresh sends reload the chosen source history. | Candidate Team histories, sender/recipient history, and announcement audience. |
| `ledger/messages.rs:768` `prepare_message` | Resolve an already scoped source and destination, reserve the ID, confirm current authority. | Source history and a cross-Team recipient history or name lookup. |
| `ledger/messages.rs:814` `submit_entry_message` | Replay source and destination, check reservation and quota, save Message, body and notice, and complete the reservation. | Source and recipient histories, quota rows, body and output work. |
| `ledger/messages.rs:1003` `seal_message` | Verify current source and remove the sender's preparation. | Source Team history and indexed preparation lookup. |
| `ledger/messages.rs:1474` `sweep_messages` | Expire pending notices, fetch remaining pending rows, replay a Team once per ordered group, check each notice and Node, and update dispositions. Then remove a bounded batch of preparations and purge a bounded batch of bodies and usage counters. | Number of live pending notices and summed histories of their Teams. Expiry UPDATE and pending-row processing have no per-call row limit. Preparation/body limits are 128 and do not cap notice reconciliation. |
| `ledger/messages/announcements.rs:340` `prepare_operator_announcement` | Validate resume or build a candidate audience and reserve the announcement proof. | Eligible Teams and their histories; checks under the same writer. |
| `ledger/messages/announcements.rs:397` `submit_announcement_with_expiry` | Verify source/expiry, restore recipient state, write parent, recipient rows, bodies and notices as one submission. | Number of recipients and their histories, message bytes and writes. |
| `ledger/message_notices.rs:916` `reserve_message_notice` | Check Worker, reload Team, revalidate current attempt, deadline and destination, and write one Delivery fence. | One Team history per candidate; the offer is yielded after this commit. |
| `ledger/message_notices.rs:1001` `retry_message_notice` | Verify Worker and Delivery, replay Team, update retry attempt and backoff through the next Event. | One Team history per retry and count of eligible retries. |
| `ledger/cancellation.rs:138` `reserve_cancellation_offer` | Check Worker and binding, replay Team and append one cancellation reservation when allowed. | One Team history per candidate. |
| `ledger/recovery.rs:170` `recover_deferred_delivery` | Check active kinds and binding, replay Team, record changed readiness and possibly register/fence a successor. | One Team history per candidate; recovery discovery runs separately. |
| `ledger/continuation.rs:212` `commit_continuation` | Recheck authorization and plan from Ledger state, await local observation confirmation, commit continuation Events and notice. | Relevant history and local observation gate; no Worker RPC is made while waiting for that gate. |
| `ledger/managed_restart.rs:143` `managed_restart_request` | Reload Team and authority, validate target, close elapsed/conflicting reservations, record the new one. | One Team history and matching restart rows. |
| `ledger/managed_restart.rs:252` `claim_managed_restart` | Authenticate and replay Team, verify expiry and phase, then confirm the live parent and observation. | One Team history; local observation gate can wait. |
| `ledger/managed_restart.rs:310` `complete_managed_restart` | Recheck reservation, reload history, confirm successor observation, and commit replacement or unseated outcome. | One Team history, relevant Delivery state and local observation gate. |
| `ledger/managed_restart.rs:416` `finish_managed_restart_unseated` | Check Worker, match reservation and write terminal phase after local parent check. | Point lookup and local check. |
| `ledger/rebind.rs:177` `save_rebind_references` | Sweep expired references and insert the supplied references. | Expired reference rows and number of targets. |
| `ledger/rebind.rs:354` `rebind_member_with_reference` | Check admission and pinned placement, replay Team, validate against the latest observation, and move the Member and affected delivery state. | Team history and affected Deliveries; local observation gate. |
| `ledger/reconnect.rs:42` `reconnect_member` | Verify destination Worker and candidate placements, replay matching Teams, lock and check local observation before commit. | Candidate Team count and histories when the Team is implicit; local observation gate. |
| `ledger/team_names.rs:139` `rename_team_with_admission` | Revalidate proof/authority, replay the Team and update the active name and command. | Selected Team history and name conflict checks. |
| `ledger/report_content.rs:162` `purge_expired_report_bodies` | Remove a bounded ordered batch of expired retained bodies. | Expired body rows and database write/commit costs. The Server schedules it every 60 seconds. |
| `ledger/event_registry.rs:532` `renew_registration` | Update a reader lease and activate newly compatible Event kinds. | Reader records and declared supported/active kinds. |
| `ledger/event_registry.rs:577` `retire` | Delete the reader and recalculate activations. | Reader records and Event kinds. |
| `ledger/event_registry.rs:609` `advertise` | Check active Event support, insert reader and assess activation. | Reader and supported Event-kind sets. |
| `code_enrollment.rs:325` `code_enrollment_as` | Read enrollment controls, recheck approver, expire stale attempts, and apply the requested state change. | Expired/active enrollment rows and the selected operation. |
| `code_enrollment.rs:385` `configure_enrollment_registry` | Update durable enrollment mode and key state. | Registry settings and rows changed by configuration. |
| `code_enrollment.rs:391` `reset_enrollment_registry` | Authorize and reset the registry. | Registry reset rows, including attempts/credentials managed by the registry. |
| `code_enrollment.rs:402` `revoke_enrolled_client` | Validate current authority and revoke the requested enrollment. | Registry lookups and changed enrollment rows. |
| `code_enrollment.rs:437` `revoke_own_enrolled_client` | Verify the supplied Client identity and revoke its own enrollment. | Point lookups and updated enrollment. |
| `workers.rs:225` `revoke_worker` | Verify bootstrap or Client authority and revoke the Node's Worker registration. | Registry reads and one Node's state update. |
| `postgres.rs:547` `migrate_with` | After getting the SQLx session lock, acquire the runtime writer lock, validate/apply migrations, and commit the schema changes. | Applied migrations, affected tables/rows, PostgreSQL DDL and WAL. The separate session lock is acquired before the writer lock. |

Paths in the table are relative to `packages/storage/src/`. The
30-second Server sweep has a two-second future budget
(`apps/server/src/lib.rs:53`, `apps/server/src/lib.rs:327`).
Expiry is not evidence of a timely commit or release. Cancellation can
drop a storage future and PostgreSQL still has to end the transaction.
The deferred, cancellation, notice and reoffer candidate-list scans
use read snapshots. Background scanning can consume resources without
directly holding the writer. Worker transport and acknowledgement
also happen outside the reservation transaction. The callbacks above
use Server-local observation, seat or generation state; database
round trips, commit/WAL and contention on local locks remain inside
the measured transaction.

## Results

All four cohorts completed. The log matched one advisory acquisition
and one COMMIT for each of 136 calls, including 12 warm-ups and four
expiry controls. The table uses 10 samples per operation per cohort.
Hold is the difference between PostgreSQL's lock-statement completion
and successful transaction-end log timestamps, at millisecond
resolution. It includes COMMIT. Quantiles use nearest rank, so each
p95 in this table is also the maximum.

| Events per Team | Live notices across eight Teams | Cohort | Sweep hold min / p50 / p95 | Notice reserve hold min / p50 / p95 | Prepared Progress hold min / p50 / p95 | Expire-only control hold |
| ---: | ---: | --- | ---: | ---: | ---: | ---: |
| 256 | 64 | Size control | 43 / 46 / 49 ms | 6 / 12 / 16 ms | 11 / 12 / 17 ms | 4 ms |
| 3,000 | 64 | A | 355 / 382 / 439 ms | 48 / 54 / 142 ms | 96 / 102 / 128 ms | 4 ms |
| 3,000 | 8 | Notice count control | 361 / 394 / 1,411 ms | 49 / 52 / 183 ms | 97 / 109 / 393 ms | 3 ms |
| 3,000 | 64 | A repeat | 357 / 382 / 424 ms | 48 / 54 / 126 ms | 89 / 98 / 114 ms | 8 ms |

The 64-notice long-history A/A sweeps had the same median and p95s
15 ms apart. They took the writer for about 3.7–3.9 times the prepared
Progress median and 7.1 times the notice reservation median. The
acquisition statement p95 was 0.011 ms in both dense sweep cohorts.
Their COMMIT p50 was 0.048 and 0.046 ms, while the other logged SQL
executions inside the writer totaled 22.345 and 21.817 ms at p50.
The application/database gap includes data transfer, decoding, replay,
sequencing and host scheduling. This probe does not isolate their CPU
costs. A sample in the notice-count control held the sweep writer for
1,411 ms, with 0.014 ms acquisition and 0.109 ms COMMIT. The source of
that individual delay is unverified. A separate offer sample had a
97.299 ms COMMIT, showing that commit stalls can affect the writer
without matching the sweep's typical time.

Each live sweep read eight full Team history ranges, once per Team.
With eight live notices rather than 64, every Team still had pending
work and the sweep still read eight ranges. When all notices expired
in the initial UPDATE, the sweep executed zero full-range queries.
This separates the cost of restoring Teams for live notices from
the cost of marking the tested number of notices expired. The data
do not quantify very large expiry UPDATEs, production traffic,
or holds on the unmeasured entry points.

### Originals and cleanup

The restricted `writer-holder.sha256` manifest SHA-256 is
`cfbff70857b16924554bff864e28515566d81977da5575391cc52469103b621e`.
The completed `summary.json` SHA-256 is
`91e8bde135c102157926fdee2bbb3c8cd9bbcf692e01b778e4fbb03396e8ad37`.
The manifest covers the fixture patch, both attempts, queue records,
probe outputs and PostgreSQL logs. Authorized readers can request access
from the project maintainers by record link and manifest checksum.
The runner stopped and removed both disposable PostgreSQL clusters
after saving their evidence. All four FIFO tickets for the two
attempts were released.

## Decision

**On hold.** The strongest measured candidate is the 30-second Message
sweep's reconciliation of live pending notices. One viable change
if it is confirmed in production is to reconcile pending notices for
one Team per writer transaction, continuing in Team order and
rechecking that Team's current notice state and eligibility under the
writer. This bounds the number of Team histories read while holding a
single transaction and gives other writers an opportunity between Teams.
The earlier Message Prepare duplicate-read proposal stays on hold.
There is no candidate build or A/B timing.

The synthetic measurements are machine- and build-dependent. They
rank the three sampled paths and cannot identify the holder behind
the historical 7.4-second waits. The minimum production observation
is one structured event for a slow writer hold with a static entry
name, elapsed milliseconds from acquisition acknowledgement to
COMMIT/ROLLBACK acknowledgement, and transaction outcome. Keep time
spent acquiring the writer out of the hold timer. If a future is
canceled before completion is observed, emit a distinct cancellation
outcome with the elapsed lower bound. Use the event timestamp to
correlate it with PostgreSQL waits. No payloads or credentials are
needed.

## Revisit conditions

Use tagged hold events around a live stall to establish the writer
entry. If they point to live-notice reconciliation, repeat the
eight-Team, 3,000-Event/eight-notice fixture with an instrumented
baseline A/A and paired candidate runs. Reopen when the per-transaction
hold p95 drops beyond the observed A/A spread and the same notices
reach the same durable states with no starvation, duplicates or missed
expiry across repeated sweeps. Include a test where one Team's history
alone is too large for the sweep budget.

## Follow-up production incident windows

The coordinator supplied four additional reported windows on
2026-12-20 JST. They are user observations. The database and Server
records needed to time-correlate them were still pending. These
reports do not change the synthetic sample counts or establish a
shared cause. The code paths below refer to baseline `7969851f`.

| Reported window | Observation | Evidence needed to attribute a delay |
| --- | --- | --- |
| 14:43–14:44 | A `session_queue` Delivery hit its deadline and confirmed non-submission. The recovery view later stayed at `checking_native_route` with no next retry. | Check the active Worker generation and recovery capability, candidate scan outcome and time, scheduled check or readiness result, and subsequent writer reservation. `checking_native_route` is a derived state with non-submission proof. `next_retry` comes from the Server's in-memory schedule, so a missing value cannot establish that a retry is pending or that a write is blocked. |
| 15:04–15:06 and 15:10–15:12 | Two Deliveries displayed `handoff_outcome_unknown`; the recipient confirmed receipt in each case. | Compare durable admission, the time native input was accepted or the recipient turn started, and the Server's recording time for the same Delivery Receipt. Delivery happened in both cases. The reported state identifies an unconfirmed handoff, with no attribution to native response, Worker reporting, receipt admission, or database commit. |
| 15:12:2x–15:12:38 | A `task read` returned `client_deadline_exceeded`. The exact start second and actor mode are unverified. | Separate CLI startup and seat observation, the Prepare and Execute authorization checks, and the report-page read. The ordinary seated `TaskRead` path at this revision acquires `WriterFence` during Prepare and during proof consumption before reading the report page. It can wait on the shared writer even though the command reads data. This observation also leaves the data read and other phases open. |

The code references are
`domain/formation/src/run/recovery.rs:376`,
`apps/server/src/formation_reads.rs:643`,
`apps/server/src/workers/registry/recovery.rs:223`,
`apps/server/src/workers/formation_entry.rs:374`,
`apps/server/src/workers/formation_entry.rs:1888` and
`apps/server/src/workers/formation_entry.rs:2093`. The report about
confirmed non-submission is distinct from the two reported handoffs.
If saved traces become available, use the reported wall-clock windows
and align the Worker source time, Server Receipt recording time, and
PostgreSQL waiter/holder intervals before classifying a shared stall.
No production reads or follow-up measurements were performed for
this addendum.
