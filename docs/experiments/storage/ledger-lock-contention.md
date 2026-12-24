+++
date = "2026-12-16"
topic = "storage"
trial_kind = "latency"
title = "Measure Ledger writer contention with eight seated callers"
status = "On hold"
reason = "The separate read snapshot trial adopted removing writer locks from status and discovery. Task append replay and the Message sweep remain open."
revisit_when = "Measure residual Task append and Message sweep contention before testing either remaining proposal against the 10,000-Event eight-seat baseline."
+++

# Ledger writer contention with eight seated callers

> Historical fixture source at `0f062f052`: [`docs/experiments/storage/fixtures/ledger-lock-contention`](https://github.com/Miraius-LLC/azami/tree/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/storage/fixtures/ledger-lock-contention).

## Preregistration

Measure the current `911a1ed9` paths on disposable PostgreSQL 19.0 and
loopback HTTP. Use a release-profile build of a disposable source archive
and the existing CLI Member/Report fixture with eight distinct verified
panes and seats. Seed one Team to 10,000 Events with Progress metadata
distributed over its eight Tasks. Seed with the existing Event encoder at
the storage seam and verify the resulting Team is readable through normal
CLI commands. Use synthetic bodies only. Product sources in the research
worktree are outside the instrumentation.

Use eight sequential warm-up calls, one per actor. Then run a sequential
comparison and eight overlapping waves with one invocation per actor.
Rotate two Message sends, two Progress submissions, two Message command
lookups and two Team status reads through the seats each wave. Use unique
Command IDs for new writes, and look up each actor's previously recorded
Message by its original Command ID. Require exit 0 and an operation-specific
result. Preserve failures and report which commands had no samples. Do
not use a live native agent or measure Door-to-turn time. The fixture
keeps a connected synthetic Worker and the ordinary periodic Message
sweep enabled.

In the archive, use the application's monotonic clock around PostgreSQL's
advisory lock call and transaction completion. Wait is request-to-grant
acknowledgement for the lock statement. Hold is grant acknowledgement
through commit or rollback acknowledgement. They include client/DB
transit at those boundaries, do not include pool checkout, and estimate
the database's writer interval. Emit only a synthetic invocation label,
RPC, interval values and completion outcome. Record command wall time
separately. Compare summary counts with the existing
[Message count](team-message-sql-counts.md) and
[Round-trip count](postgres-cli-round-trips.md) records. Use the earlier
[credential writer](member-credential-writer-hold.md) work to distinguish
full replay from incremental credential revalidation.

Run the same source and synthetic workload twice, once with numeric lock
events and once without them, in independent fresh databases. Keep the
serial and mixed phases separate. Compare wall-time medians to estimate
probe overhead, and report n, median, p95 and max as descriptive values.
Capture the release test/CLI hashes, fixture digest, host load, output
hashes and cleanup. Compare only measurements at the same boundary.
Use the measurements for prioritization. Adoption of a change requires
a separate comparison that preserves current revocation, placement,
reconciliation, and message privacy behavior.

As a separate supplement, leave the connection open 32 seconds after the
same workload to observe a scheduled sweep. Report it separately from the
primary contention table.

## Conditions

The disposable PostgreSQL 19.0 cluster bound only to loopback. The Server,
database, and eight CLI processes ran on a shared macOS host over HTTP.
The one-minute load average ranged from 12.45 to 12.53 during the main
comparison. The eight independently seated panes belonged to one synthetic
Worker. There was no Delivery stream, agent input, or Receipt in this
fixture. Both CLI arms verified 8 warm-ups, 8 sequential calls and 64
mixed calls. The two arms ran consecutively against fresh databases.
Neither arm needed production services or credentials.

The 10,000-Event synthetic Team had an initial placement, eight active
Tasks, eight seed Messages with pending notices, and mostly retained
Progress metadata. The ordered synthetic Progress payload digest was
`5a2bcc38e2a299a05b81b795ab665dcb28bf451ff01ba7041c53a09e5973e5ae`
in both runs. The workload used the same-Team Message route. A named
cross-Team send can replay a second history and its numbers can differ.

The [raw outputs, machine conditions, counts, and SHA-256 manifest](fixtures/ledger-lock-contention/evidence/)
are tracked with the [reproduction fixtures](fixtures/ledger-lock-contention/).
The first setup stopped at compilation because the temporary overlay
used an incompatible error conversion and digest format. After those were
fixed, the next setup stopped before any calls because the PostgreSQL 19
`createdb` binary could not load its libpq symbol. The recorded run used
the compatible PostgreSQL client from PATH. Those attempts yielded no
lock timings and are excluded from the completed cohorts.

## Results

Wait and hold are totals **per completed CLI invocation**, in milliseconds.
Each sample sums all writer acquisitions for that invocation. p95 uses
nearest rank and equals max in these samples of 16. The single-caller
comparison has two samples per operation. See the
[stage-level trace summary](fixtures/ledger-lock-contention/evidence/summary.txt)
for the individual RPC distributions and maxima.

| Operation | Writer acquisitions | Serial wait / hold median (n=2) | Mixed wait median / p95 (n=16) | Mixed hold median / p95 (n=16) | Mixed CLI p95 with / without trace |
| --- | ---: | ---: | ---: | ---: | ---: |
| Message send through durable commit | 5 | 0.298 / 45.232 | 288.375 / 307.325 | 60.600 / 84.629 | 475.673 / 459.467 |
| Task Progress write | 2 | 0.115 / 48.606 | 164.309 / 237.558 | 54.724 / 65.827 | 331.076 / 329.230 |
| Message status by Command ID | 4 | 0.216 / 43.046 | 249.393 / 317.138 | 61.192 / 80.283 | 449.358 / 453.848 |
| Team status | 2 | 0.123 / 35.933 | 202.545 / 245.361 | 41.699 / 63.501 | 407.906 / 382.356 |

Mixed CLI medians with/without tracing were 450.916/449.396 ms (send),
240.828/257.339 ms (Progress), 411.782/402.246 ms (lookup), and
307.864/298.429 ms (Team status). The changes range from -16.511 to
+9.536 ms. This control supplies a variability bound for this run and
does not isolate tracing cost from changing co-tenancy. The experiment
does not account for the reported 1.0–1.9 s production tail. Pool checkout,
transaction setup, CLI launch, and native Delivery are outside the
measured writer intervals.

Each eight-caller wave took 26 command writer acquisitions. In the
supplement, the ordinary Message sweep had 0.086 ms of wait and 20.396 ms
of hold in one sample with the same 10,000-Event Team and pending notices.
It fired after the mixed commands, so this measures occupancy without an
overlapping burst. The trace cannot separate replay from the sweep SQL
inside that hold.

The send's mixed median hold by stage was 23.281 ms for discovery,
1.077/0.391 ms for credential preparation/exchange, and 14.341/15.938 ms
for Message preparation/submission. The two short credential stages
waited 120.651/33.629 ms at their respective medians when sharing the
writer queue. The status lookup's final read held the writer 26.222 ms.
Team status spent 15.862/24.935 ms in its two writer transactions.
Progress held 17.121 ms at preparation and 38.877 ms in the transaction
that admitted and appended the write. Stage medians come from separate
distributions and cannot be added to reconstruct a command median.

## Writer boundaries

- **Global lock.** At `911a1ed9`,
  [postgres.rs:293–300](../../../packages/storage/src/postgres.rs#L293)
  uses one PostgreSQL transaction advisory lock key for the Ledger.
  [ledger.rs:132–174](../../../packages/storage/src/ledger.rs#L132)
  already separates repeatable-read, read-only snapshots from writer
  transactions. Read-only snapshots give one durable view of the
  registration, placement, and data. They can return the view as of that
  snapshot. Mutations and final authority issuance still need their
  durable checks at the writer fence. See
  [PostgreSQL transaction isolation](https://www.postgresql.org/docs/current/transaction-iso.html#XACT-REPEATABLE-READ)
  and [advisory locks](https://www.postgresql.org/docs/current/explicit-locking.html#ADVISORY-LOCKS).
- **Legacy discovery and Message status.**
  [ledger.rs:1243–1274](../../../packages/storage/src/ledger.rs#L1243)
  explicitly takes the writer for current durable Worker registration,
  scoped seat discovery, and observation confirmation. It writes no rows.
  [workers.rs:867–924](../../../apps/server/src/workers.rs#L867) checks the
  live generation/revision around discovery. Treat the result as a
  snapshot hint and keep the subsequent fenced credential checks.
  [messages.rs:351–369](../../../packages/storage/src/ledger/messages.rs#L351)
  verifies live authority and placement.
  [messages.rs:681–713](../../../packages/storage/src/ledger/messages.rs#L681)
  looks up an existing receipt or preparation and its current notice
  state, with no mutation. A snapshot must still bind receipt visibility
  to the original source and placement and preserve an unavailable answer
  for unauthorized lookups. Body and inbox reads hold the writer too
  ([messages.rs:869–946](../../../packages/storage/src/ledger/messages.rs#L869)).
  They were outside the workload. They additionally need retention and
  private sender/recipient visibility checks.
- **Credential preparation and Team status.** The legacy preparation
  issues a scoped in-memory proof, and exchange issues the credential
  ([workers.rs:927–1006](../../../apps/server/src/workers.rs#L927)).
  [ledger.rs:1289–1341](../../../packages/storage/src/ledger.rs#L1289)
  rechecks registration, Team position, and changed Events under the
  writer. Ordinary Events already use the adopted incremental path.
  Taking out issuance's fence would let a revoked registration or seat
  receive proof as current. Team status takes the writer for preparation
  and proof consumption
  ([member_entry.rs:87–149](../../../packages/storage/src/ledger/member_entry.rs#L87),
  [formation_entry.rs:1002–1046](../../../apps/server/src/workers/formation_entry.rs#L1002)).
  It then independently reads the placement, generation Event, and
  actual data from a checked snapshot
  ([member_entry.rs:336–387](../../../packages/storage/src/ledger/member_entry.rs#L336),
  [formation_entry.rs:1116–1145](../../../apps/server/src/workers/formation_entry.rs#L1116)).
  [ADR 0012](../../adr/0012-shared-formation-command-entry.md#trusted-inputs-and-revocation)
  requires the snapshot and final live observation for reads. It
  explicitly requires writer fences at preparation and execution for
  **writes**, including post-lock admission and a final live veto.
  [ADR 0005](../../adr/0005-storage-and-speed.md#ledger-and-retention)
  describes the separate
  read-only path. Preserve the one-use proof, exact placement Event
  across a move away and back, and the final live veto. Preserve the
  late-Receipt exception for the ended Team's coordinator.
- **Tests defining the boundary.**
  [The discovery contract](../../../packages/storage/src/ledger/member_discovery_tests.rs#L68)
  asserts read-only effects, scoped/complete results, and the live check.
  [The observation-race test](../../../apps/server/src/workers/tests.rs#L3684)
  rejects a changed observation during discovery. The
  [placement contract](../../../packages/storage/src/ledger/member_discovery_tests.rs#L708)
  distinguishes a moved-and-returned seat from the original placement.
  [The write/revocation test](../../../apps/server/src/workers/tests.rs#L4753)
  intentionally orders revocation after an admitted write.
  [The Message tests](../../../packages/storage/src/ledger/messages/tests.rs#L804)
  cover stale prepared recipients and receipt/body visibility.
  Retain the first-writer/duplicate-command behavior of
  [simultaneous Message submission](../../../packages/storage/src/ledger/messages/tests.rs#L377).
- **Replay under the writer.** Message preparation and submission load
  current source history and validate the destination before changing
  durable preparation, deduplication, quotas, and notice state
  ([messages.rs:288–407](../../../packages/storage/src/ledger/messages.rs#L288),
  [messages.rs:467–657](../../../packages/storage/src/ledger/messages.rs#L467)).
  Same-Team routing reuses the source projection. Admission for a
  prepared Task write reads and replays placement history, then the
  append path loads history again for domain validation
  ([member_entry.rs:254–260](../../../packages/storage/src/ledger/member_entry.rs#L254),
  [ledger.rs:2708–2729](../../../packages/storage/src/ledger.rs#L2708),
  [ledger.rs:3232–3311](../../../packages/storage/src/ledger.rs#L3232)).
  The 30-second
  [Server sweep](../../../apps/server/src/lib.rs#L329) grabs the same
  writer and loads each pending Team history before checking notice/Node
  state
  ([messages.rs:956–968](../../../packages/storage/src/ledger/messages.rs#L956),
  [message_notices.rs:266–306](../../../packages/storage/src/ledger/message_notices.rs#L266)).
  Candidate collection and history decoding can precede the writer.
  Deadline, current Node/placement, and pending disposition must still
  linearize before publishing a terminal change or updating quota.

## Decision

The trial establishes a baseline and ranks follow-up candidates. Product
code has not been changed. Estimates below are product Rust delta ranges
before tests, derived from the existing adapters and call sites. Hold
estimates refer to released writer occupancy, not guaranteed CLI savings.
They overlap when two proposals eliminate the same replay.

1. **Move status and discovery to the existing authorized read snapshot.**
   Start with Team status preparation/consumption and the pure legacy
   discovery and Message receipt lookup. Remove two writer acquisitions
   from Team status, two from Message lookup, and one from send; leave the
   actual credential exchange and writes fenced. Observed transferable
   stage holds were about 41 ms for Team status, 47 ms across the two
   lookup stages, and 23 ms for send discovery under contention. The
   freed capacity applies even when read wall time still includes replay.
   Estimate 35–65 changed lines for Team status and 25–50 for discovery
   plus lookup. Use the existing read transaction and Worker verification
   on its connection. Prove revocation committed before the snapshot is
   rejected, observations changed during the read are vetoed, and
   moved-and-returned placements and unauthorized receipt lookups are
   still rejected. Keep the existing snapshot and live checks that
   authorize the returned data.
2. **Reuse the authorized Team history inside actual Task writes.**
   Pass the explicit target's same-transaction history/projection from
   preparation admission into ordinary Progress append validation, or
   remove the second replay at the existing caller if possible. One
   writer-side replay avoided, zero acquisitions removed. Serial Progress
   holds about 30.6 ms at execution, compared with about 17.1 ms at
   admission-shaped reading in the mixed run. Treat roughly 10–18 ms as
   a testable target for the removable history load and replay, not an
   attribution of the whole execution time. Estimate 35–60 changed
   lines. Keep admission after the lock, stored Command ID and body
   verification, final observation, and single commit coupling of Event
   and Report body. Avoid adding a projection table or caching across
   transactions for this proposal.
3. **Read sweep candidates and decode their histories outside the writer.**
   Apply only dispositions for notices still pending with matching Team
   sequence and current Node and placement authority. Keep expiry and
   quota accounting atomic. The saving should scale with the number of
   affected histories. The 20.396 ms single-Team sweep and the
   protected reads suggest a
   10–18 ms writer-occupancy opportunity per Team, with a fresh snapshot
   and cheap writer verification subtracted. Estimate 45–75 changed
   lines. On a changed sequence, leave the notice pending for the next
   scan. Verify repeated unrelated Progress cannot indefinitely defer
   necessary cleanup or revive a stale Delivery; retain deadline
   processing under the writer and avoid adding a new persistent queue.
   Revisit only with distinct Team histories and measured contention or
   skipped maintenance work.

The replay work inside Message submission and final credential issuance
is outside these initial cuts. The former has to atomically revalidate
and commit the pinned authorization, Message, quota, and notice. The
latter already avoids the full replay on ordinary changes. Leave Delivery
reservation, binding, authorization and Receipt locks alone until a
separate fixture measures their occupancy and preserves their ordering.
The member-provided count for those paths was three locks before input
and one for Receipt. This trial directly verified five through send
commit and four on lookup.

### 2026-12-16 follow-up

Proposal 1 was adopted in the
[read snapshot trial](read-snapshots-without-writer.md#results).
Its measured writer-lock counts fell from two to zero for Team status,
four to two for Message lookup, and five to four for Message send.
Proposals 2 and 3 remain open. The original contention results above
describe the baseline.

## Revisit conditions

Compare candidates under the same eight-seat, 10,000-Event workload and
lock boundaries, interleaving runs against independent fresh databases.
Require a reduction larger than run-to-run variation in writer occupancy
and tail wait without weakening revoked-Node, moved-seat, duplicate-Command
ID, cancellation/input ordering, or unknown-commit reconciliation tests.
Use several Teams and an overlap with periodic maintenance to assess
proposal 3. Use a separate traced native Worker when evaluating the
post-commit steps and record the Receipt independently.
