+++
topic = "server"
date = "2026-12-20"
trial_kind = "diagnosis"
title = "Avoid replaying an unchanged Team while a reoffer waits for admission"
status = "Adopted"
reason = "Unchanged reoffer polling loaded zero full histories on both backends, down from 63 per simulated minute."
revisit_when = "Compare a pending reoffer on the same history over one minute of polling on SQLite and PostgreSQL."
+++

# Avoid replaying an unchanged Team while a reoffer waits for admission

## Preregistration

Compare one normal Task reoffer while its current generation waits for
admission. Hold the Team history, seat, generation, observation,
connection and clock schedule fixed. In each sample, perform the
admission predicate at the 63 poll times in the first minute
(100 ms exponential backoff capped at 1 s, starting at 0 ms).
Drive the poll schedule without an actual minute of idle sleep.
Count full history reads and the Event rows they return separately
from scalar Ledger reads. The original arm starts each wait without
a recorded sequence and evaluates the existing full replay. The
candidate uses the confirmed sequence from offer assembly. Record
the initial replay for assembling the offer separately because it
occurs before polling in both arms. Preserve the waiting decision on
every poll and ensure a committed change invalidates the reuse.
Use the existing replacement-server fixture and extend its Team history
with 20,000 synthetic Message Events. Use the same persisted fixture
and test-profile executable for A/A and A/B with the two predicate
paths in one executable. The comparison is scoped to the admission
predicate, excluding other scans and RPC traffic.

Use sequential samples on disposable SQLite (tmpfs) and PostgreSQL
on one Linux development runner with the shared heavy-check queue.
Warm each arm once, then run one A/A pair and two A/B pairs with
alternating order. Count results must agree within A/A. Adopt if both
backends remove all full history reads during the unchanged wait and
the changed-history case retains the existing decision. A failed
fixture, disagreement between arms or unavailable backend is recorded.
Wall-clock, CPU and live Server performance are outside the trial.

## Conditions

The branch starts at `4a6c4a9f`. Arm A exercises the existing replay
predicate through the uncached path of the candidate executable.
Arm B supplies the sequence from the verified history. The test
asserts the same waiting result on each call. Its task-local counter
measures completed calls to the full Run history reader and the
number of Event rows returned. A scalar result is one sequence per
unchanged poll. The simulated minute is a fixed comparison interval
and does not extend the Server's configured admission timeout.

The fixture first records a real replacement offer. The production
entry is `apps/server/src/workers/registry.rs` in
`DeliveryRecovery::next_offer`. The shared SQLite and PostgreSQL
fixtures are the two
`replacement_server_reoffers_committed_delivery_without_assignment_retry`
tests in `apps/server/src/workers/tests.rs`. Set
`AZAMI_REOFFER_WAIT_TRIAL=1` and run the matching test with
`--exact --nocapture`. The PostgreSQL case additionally requires
`--ignored`, a fresh database URL in `AZAMI_TEST_POSTGRES_URL`, and
`AZAMI_TEST_POSTGRES_DISPOSABLE=1`. Without the trial flag the test
also exercises the existing admission transition and deadline.

The runner was a Linux 7.3.6 x86-64 KVM guest with an AMD Ryzen 9
9955HX and 32 visible CPUs (0–31). Builds used Rust and Cargo
1.100.1, `cargo test --locked -j 8 -p azami-server --lib --no-run`,
and the unoptimized test profile with debug info and incremental
compilation disabled. Samples ran sequentially in the shared queue;
host load outside this job was uncontrolled. The SQLite test uses
an in-memory Ledger with tmpfs for temporary files. The preregistration
named tmpfs as the SQLite placement. The in-memory fixture exercises
the same query and measures row counts only.

SQLite completed at `d68b4ba73bdcd437dbc2c404c8412fada6abd08c`
with test executable SHA-256
`f6a7eaa2908ffcc2e4d23da574e90733921e888a77ee1a598334f80f954aba75`.
The PostgreSQL retry and final behavior checks used
`c478a3bf71b51e61bf5c173ff256ec5c64008b48`, including only a
rearranged wait guard and a test-build configuration adjustment
after the SQLite measurement. Its test executable SHA-256 was
`70ec06349248419e348b03817110434fb425f5abef3ae53e5394f86824330076`.
PostgreSQL 19.0 used a temporary directory on local ext4 and a Unix
socket. One-minute load at sample launch was 18.19 for SQLite and
10.61 for PostgreSQL.

## Results

The same 20,024-Event Team remained eligible and waiting on both
backends for all 63 calls in every arm. One replay to assemble the
offer precedes these counts in both arms.

| Backend | A full reads | B full reads | A Event rows | B Event rows | B sequence results |
| --- | ---: | ---: | ---: | ---: | ---: |
| SQLite | 63 | 0 | 1,261,512 | 0 | 63 |
| PostgreSQL | 63 | 0 | 1,261,512 | 0 | 63 |

Each backend completed one warm-up per arm, one A/A pair and two
A/B pairs in opposite orders. The A/A spread was zero for both full
reads and Event rows. The counts for this fixture and schedule do
not depend on runner speed. Physical I/O, CPU, elapsed time and the
effect of other recovery scans were not measured.

The first PostgreSQL attempt stopped before obtaining samples
because its path selected the client installation's `initdb`, which
could not find the Server executable. The SQLite samples completed in
that attempt and were retained. The retry used a matching Server
installation and a new disposable database, with no PostgreSQL
samples discarded.

The [raw samples](reoffer-admission-wait-replay.tsv) contain all
16 observations. SHA-256
`b1f52825ba46163ecd5a3e6617b2e008890ab3d54cb3c48aa7bebace9261ef3a`.

The final Server unit test suite passed 110 tests with 16 ignored.
The selected PostgreSQL replacement test passed separately against
a fresh database with the trial flag unset. Formatting and Clippy for
Server and Storage tests passed. The workspace-wide check and a build
or deployment of the daily branch were not run. Both trial build
targets and disposable databases were removed after verification.

## Decision

Reuse the positive admission-wait decision while the committed Team
sequence is equal to the one read when assembling the offer or
replaying a changed history. Keep the same connection, observation,
deadline and durable reoffer checks. An advanced sequence triggers
the original replay and predicate. The ordinary replacement fixture
also checks that an admitted Delivery lets the next offer through.
No persistent cache, schema or RPC change is involved.

## Revisit conditions

Compare the same schedule and fixture again if stable polls start
reading Event payloads or if the scope expands to Message notice
discovery or the notification sweep. Measure those paths separately
with the database clock and Node state allowed to change.

## Historical follow-up with independent notice preparation

The follow-up at `76fbf0a1f` repeated the same 20,024-Event fixture
after integrating independent Task, cancellation and Message notice
preparation. The first attempt passed the cancellation writer case
and stopped before sampling because a replaced subscription with an
unpublished Message reservation ended without the expected retryable
error. The follow-up preserved that error on generation replacement.

SQLite in memory and PostgreSQL 19.0 on tmpfs used the same Linux test
executable. Each backend completed one warm-up per arm, one A/A pair
and two A/B pairs in opposite orders. A/A variation was zero. The
control again loaded 63 full histories and returned 1,261,512 Event
rows per sample. The sequence-aware arm loaded zero full histories
and returned zero Event rows with the same waiting decisions. The
16 added observations matched the tracked sample file byte for byte.
The subscription fixture issued a due Task check while a held SQLite
writer blocked cancellation preparation. Without the measurement
flag, it also read zero full histories on the unchanged admission
wait and resumed after admission on both backends.

The selected Server checks passed on SQLite (16) and PostgreSQL (3).
One Storage scan check, formatting, targeted Clippy and strict
OpenSpec validation passed. The full workspace and deployment were
outside the trial. Notice latency and the frequency of writer
overlap in production remain unmeasured. The
[current scheduling decision](current-recovery-contention.md#decision-and-remaining-scheduling-threshold)
applies to the separate production change.

| Restricted evidence | SHA-256 |
| --- | --- |
| Test executable | `ecd6f81949375ed4fe77f67401bbd5bbd19dfd2fe39ab6285f33b1a2cb94e36b` |
| Stopped run | `2edb80afe3c92646b3c6498e6b9ac9ab7981c616187b529e9c59721280ce6b3f` |
| Completed run | `12f4cfb1fa2229b01fc2d04d8a9202c2e371eafeeeb3ed82dafa62b272ed656c` |
