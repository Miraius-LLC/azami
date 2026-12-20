+++
[[trials]]
date = "2026-12-21"
topic = "storage"
trial_kind = "latency"
title = "Measure history reads for Member listing"
status = "Adopted"
reason = "The enrolled Member list stopped rereading complete warm histories on both backends, with equivalent responses."
anchor = "results"

[[trials]]
date = "2026-12-21"
topic = "storage"
trial_kind = "latency"
title = "Member listing with a changing observation timestamp"
status = "Stopped"
reason = "The byte comparison included the receipt time of the refreshed observation."
revisit_when = "Compare the same enrolled Prepare and Execute responses after excluding the two volatile observation fields."
anchor = "stopped-attempts"

[[trials]]
date = "2026-12-21"
topic = "storage"
trial_kind = "latency"
title = "Member listing with a short fixture Worker lease"
status = "Stopped"
reason = "The Worker lease expired before the baseline sampling finished."
revisit_when = "Repeat the same 12 warm requests per command with a lease longer than the timed cohort."
anchor = "stopped-attempts"
+++

# Measure history reads for Member listing

## Preregistration

Use the integration base `fb0f82b9`. Compare the same authenticated
implicit and explicitly scoped Member list requests and an implicit
Member show control. Count complete history reads and returned Event
rows across Prepare and Execute, including the first request and
subsequent reads on the same Server. Distinguish a cold read from a
read after a write. Use both file-backed SQLite and PostgreSQL 19
on disposable stores.

Seed one Team with about 46,500 Events. Hold placement, role and
observation fixed between arms, and compare normalized response bytes.
Keep authorization, ordering and CLI output unchanged. Aim to remove
unnecessary full reads without adding any table, index, migration or
cache. Compare the same number of timed requests per backend and arm,
alternating order. The target is a Member list median below 200 ms on
the loopback fixture. Record normal and tracing runs separately.

## Conditions

The baseline was `fb0f82b9` and the candidate was `cf19ccf9`.
The measured entry point was the enrolled Worker's authenticated
`PrepareFormationEntry` and `ExecuteFormationEntry` requests over
loopback, with the timer starting before Prepare and stopping after
the Execute response body arrived. The fixture used the real router
and a fresh migrated store for each cohort, on a shared Linux x86-64
VM with 32 virtual CPUs on a Ryzen 9 9955HX, Rust 1.100.1, a dev build
with debug information disabled, file-backed SQLite on tmpfs, and
PostgreSQL 19.0 on tmpfs. Requests ran serially under the shared
queue. The sample includes the network and handler work in those two
requests. CLI startup, client-to-Worker traffic, and deployment
latency were outside the timer.

The fixture used a synthetic Team with one seated coordinator, a
stable Worker binding, and 46,526 Events, including 46,524 Message
facts. This mix isolates large history reads. Open Tasks and Reports
can add projection work in a deployed Team. The input was identical
per backend and arm. All samples refreshed the current Worker
observation before starting the timer. Comparing response bytes
excluded only observation age and receipt timestamps, which vary
with wall-clock time.
Load sampled during the paired runs ranged from 2.5 to 4.0 on the
32-vCPU VM. The shared queue sequenced the probes. Background host
activity was uncontrolled.

Each process ran one cold implicit list, then warm implicit list,
explicit Team list, and implicit Member show samples in that order.
The preparatory baseline census and before/after tracing cohorts
counted complete Event streams and returned Event rows, with the
`cold_snapshot` trace identifying a fill also counted by `range`.
Timed cohorts ran in A1/B1/B2/A2 order, taking 12 warm samples per
command per process. A1 and A2 also give the spread between repeated
baseline processes. The trace and timing cohorts used identical
input sizes. The recorded durations depend on the machine and
workload.

### Stopped attempts

The first timing attempt stopped on a comparison of the refreshed
observation's receipt timestamps. The second stopped when the
fixture's 30-second Worker lease expired during baseline sampling.
The final run excluded the two volatile observation fields and
extended the fixture lease to 600 seconds. The stopped samples stay
in the raw record and are excluded from the comparison.

## Results

### Full history rows

| Command and cache condition | Baseline Prepare + Execute | Candidate Prepare + Execute |
| --- | ---: | ---: |
| Member list, implicit Team, cold | 46,526 + 93,052 | 46,526 + 0 |
| Member list, implicit Team, warm | 46,526 + 46,526 | 0 + 0 |
| Member list, explicit Team, warm | 46,526 + 46,526 | 0 + 0 |
| Member show, implicit Team, warm | 46,526 + 46,526 | 46,526 + 46,526 |

In the baseline, the implicit list streamed the Team's full history
during Prepare and again when Execute consumed the proof. On the
first call, Execute also filled the existing committed snapshot
for its status response. The explicit list streamed in Prepare and
read the full history when assembling its recipients in Execute.
These full reads occurred on consecutive requests with no Ledger
write between them. The Member show control followed the same proof
path as the old implicit list.

The candidate points Member list at the same shared snapshot path
as Team show in `apps/server/src/workers/formation_entry.rs:384`.
The warm implicit list still consults this snapshot and the database
range queries can return a committed suffix. The explicit list
reads the current seats and their placement facts through
`packages/storage/src/ledger/member_entry.rs:807` instead of
replaying the Team in Execute. For the one-seat fixture this is one
seat row and two point Event rows, for the Team start and the seat's
role. A rebound seat can require additional point reads. Point reads
are outside the full-history counts above.

### Timing and response parity

Durations are milliseconds for both RPCs, with 24 warm samples per
cell. Percentiles use nearest rank for p95 and p99. The p99 is the
maximum at this sample size.

| Backend | Command | Baseline p50 / p95 / p99 | Candidate p50 / p95 / p99 |
| --- | --- | ---: | ---: |
| SQLite | Member list, implicit Team | 2,591.0 / 3,173.8 / 3,341.0 | 14.0 / 20.6 / 22.0 |
| SQLite | Member list, explicit Team | 2,458.2 / 2,992.9 / 3,096.4 | 5.5 / 6.0 / 8.6 |
| SQLite | Member show, implicit Team | 2,988.2 / 3,567.8 / 3,763.2 | 3,080.8 / 3,473.5 / 4,144.3 |
| PostgreSQL 19 | Member list, implicit Team | 947.5 / 1,269.1 / 1,273.4 | 13.2 / 24.0 / 24.1 |
| PostgreSQL 19 | Member list, explicit Team | 754.2 / 1,143.5 / 1,143.9 | 14.2 / 18.2 / 18.3 |
| PostgreSQL 19 | Member show, implicit Team | 777.5 / 1,164.8 / 1,197.2 | 1,018.6 / 1,211.8 / 1,291.3 |

The two SQLite baseline medians for the implicit list were 2,491.2
and 2,664.7 ms. The two PostgreSQL baseline medians were 947.5 and
951.5 ms. The cold candidate calls were 863.4 and 1,420.7 ms on
SQLite and 291.9 and 456.6 ms on PostgreSQL, dominated by the first
history fill. The explicit Team samples used the already loaded
snapshot from the preceding implicit list. The Member show control
continued to stream the history twice. All three commands produced
matching normalized response bytes in all four paired cohorts per
backend. The paired run exited 0.

### First read after a committed Message

A separate trace committed one Message after the cold implicit
list, adding two Events. On both backends, the next baseline
request decoded 46,528 rows in Prepare and 46,530 in Execute, including
two suffix rows in its status snapshot. The candidate read only
the two new Events in Prepare, then returned zero history rows in
Execute. The follow-up isolates what changes after a single commit
from the no-write samples used for the latency comparison. All four
traced cohorts completed with exit 0.

### Originals

[Sample output and digests](fixtures/member-list-history-reads.txt)
contains the phase boundaries and row counts for traced runs, all
paired sample timings, and SHA-256 digests for the original logs,
normalized responses, and probe executables. Routine phase markers
from the timed cohorts and diagnostic details from the stopped
attempts were left out of the tracked extract. The original logs
are available from the maintainers by digest.
The tracked extract has SHA-256
`78d1e289b07bc574c60c52307d51cb5e51d6b720e1e28fff3875c83e96b16361`.

The disposable PostgreSQL clusters stopped successfully. Cleanup
removed the five disposable store directories and the probe build
target. Logs, response digests, and probe executables were retained
as evidence.

## Decision

Use the existing committed snapshot for proof processing and the
current seat rows for explicit recipient lists. The warm fixture
clears the 200 ms target on both backends. The implicit list uses
the status path because it also presents current Task and Report
information. The change uses the existing seats, Events, and
snapshot ownership without adding a table, index, migration, or
cache. The macOS SQLite check passed six targeted tests, including
the CLI's seated list, with exit 0. All-target Clippy for the
Server, application, and storage crates also exited 0.

## Revisit conditions

For a deployed or cold request target of 200 ms, measure the same
CLI command through a real Worker and Server after placement on a
representative mixed history. Separate first history fill,
in-process projection, and client time. For Member show, compare the
existing seat lookup separately using the same seat and output.
