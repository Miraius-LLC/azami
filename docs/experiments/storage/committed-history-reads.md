+++
[[trials]]
date = "2026-12-20"
topic = "storage"
trial_kind = "cpu"
title = "Reuse committed Team history in wait and directory reads"
status = "Adopted"
reason = "Held waits and Team directory Execute decoded fewer Events and used less CPU while preserving the existing wait SQL budget."

[[trials]]
date = "2026-12-21"
topic = "storage"
trial_kind = "latency"
title = "Share committed Ledger Events across reads and writes"
status = "Adopted"
reason = "Sharing committed chunks eliminated 37,700 writer-held Event copies while preserving the wait snapshot and the one-row history query."
anchor = "shared-reader-writer-follow-up"

[[trials]]
date = "2026-12-21"
topic = "storage"
trial_kind = "diagnosis"
title = "Count chunk visits in a tail-only Team history read"
status = "On hold"
reason = "At 41,798 Events the warm cursor checked 69 cached chunks, partitioned once, and decoded no Events from SQL."
anchor = "tail-traversal-follow-up"
revisit_when = "If production CPU points to chunk traversal, compare tail cursor work under the same append trace and a representative long-lived cache."

[[trials]]
date = "2026-12-21"
topic = "storage"
trial_kind = "diagnosis"
title = "Reuse committed history for routine Member reads"
status = "Adopted"
reason = "Five warmed commands decoded zero unchanged Events. With one Event appended per command, each decoded one Event."
anchor = "routine-member-read-follow-up"
+++

# Committed Team history in read snapshots

> Historical fixture source at `0f062f052`: [`docs/experiments/storage/fixtures/committed-history-reads`](https://github.com/Miraius-LLC/azami/tree/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/storage/fixtures/committed-history-reads).

## Preregistration

Compare `65c2816f` with the same source plus read-side history reuse.
Use the 80,000-Event fixture from source commit `b581141b`
with nine Teams, three Workers, and 30 CLI windows. Apply the same probe
to both arms. Run two cold/warm samples per arm on the same Linux
machine and isolated PostgreSQL 19. The main measures are decoded
Event rows and exclusive CPU per entry, including held Task waits and
both Team directory stages. Record heartbeat failures, foreground
exit codes, and incomplete runs separately. Require unchanged authority
and read results through placement and Team changes, and lower
Event reads at the targeted entries. Compare CPU against baseline
variation. Do not use a deployment, or change recovery scans.

## Conditions

The baseline is `65c2816f`, the first candidate was `c10fe2f5`, and
the final candidate is `1d6c3516`.
The overlay and runner under `fixtures/after-writer-reuse/` in
source commit `b581141b` supplied both binaries. Both arms used their
release CLI with a two-thread Tokio executor, a fresh loopback PostgreSQL
19.0 database, and Linux x86-64 KVM with 32 logical CPUs and no affinity
or CPU quota. The Cargo toolchain was Rust 1.100.1. The simulated Worker
has the fixture heartbeat and exits that heartbeat loop on failure.
The fixture reports foreground CLI exits, but per-request retry reasons
and scheduler queue time are outside the probes.

The seed digest was
`c7c9c247f5c0add5b5ab9581cb49842c48d88a6d86ca63a318bcaa1242462885`.
Each sample started a new Server and subscribed three Workers. Cold
and warm phases lasted about 36 seconds each. Each phase held 12 Task
waits and issued one Progress submission and three waves of 18
foreground reads. The full command, normalized output fields and
attribution rules are under Conditions in
`server-cpu-after-writer-reuse.md` from source commit `b581141b`.
The first baseline finished before the candidate build. The second
baseline overlapped part of the candidate compilation in the shared
queue and is retained as a co-loaded attempt.

## Results

The first candidate completed the same workload twice without a
heartbeat timeout or a foreground failure. A separate round-trip
contract found one additional wait statement. The separate sequence
probe preceded the suffix query when a cached prefix was behind.
The final candidate returns the visible prefix marker and the suffix
in one statement. The marker carries boundary metadata. Only the suffix is decoded. If the prefix is newer than the snapshot, the
same query returns the complete visible history instead.

The [first](fixtures/committed-history-reads/pilot-1.txt)
and [second](fixtures/committed-history-reads/pilot-2.txt) pilot logs
preserve the initial candidate measurements. They are excluded from the
final comparison. The initial candidate test binary SHA-256 was
`e13762be85e085510ec4fda2af2ddb78c724fd478e11f4add2c8ebeeddbaff87`.

The comparison uses two baseline windows per phase from the first
run and the rerun. Neither overlapped our candidate compilation. The rerun completed both windows and all
216 scheduled heartbeat requests. After the last window, the fixture
closed subscriptions before joining heartbeat tasks. A racing
heartbeat received an expired connection and the process exited 101.
Its measured windows are included for CPU variation and its teardown
failure is recorded. The separate co-loaded baseline had a heartbeat
deadline inside its warm window. Warm heartbeat requests fell from
108 to 78, while all 54 foreground reads in each window still
succeeded. That run exited 101 and is excluded from the CPU comparison.

The normalized logs retain SQL statement and returned-row counts,
decoded Event rows, exclusive Server CPU and foreground exit codes.
The original SHA-256 values below identify the corresponding full
journals. To request one, contact the maintainers with the checksum
and a link to this record.

| Journal | SHA-256 |
| --- | --- |
| [Baseline 1](fixtures/committed-history-reads/baseline-1.txt) | `015719d0160b4e3a94bc12a15b20ce877b783ddb6f9601885cac6b3c458d8c51` |
| [Co-loaded baseline](fixtures/committed-history-reads/baseline-2.txt) | `8bcb2ce2dc5a9a9ae27febe26e178de7cf6ec2a65d0e6482db9ad04ad49d86d9` |
| [Baseline rerun](fixtures/committed-history-reads/baseline-repeat.txt) | `c1968de97e2e4ef6608b966814e71a2b1b6632a569c6f90cefec98b2a2f078ca` |
| [Pilot 1](fixtures/committed-history-reads/pilot-1.txt) | `069f11a3b5d125d0eb8f4ef8534ec53a157077d062febe78130e59e6d3854328` |
| [Pilot 2](fixtures/committed-history-reads/pilot-2.txt) | `a8ea809424a8217f0f17f1e263e1c8824def478bcf66511024e14384e21a60c3` |
| [Final 1](fixtures/committed-history-reads/final-1.txt) | `e723d61c9e4b4401afa53c8790754780a80095efc9ea48b749e61734c97b4f60` |
| [Final 2](fixtures/committed-history-reads/final-2.txt) | `765fcde0c5c99557fa4a861b9d899db3defc20150a0f49610889d7122a2f721e` |

The baseline test binary SHA-256 was
`f294ef421acdeb856f48015fc48df63be2498f2c2395d8206209201866df3764`.
The final test binary SHA-256 was
`a04f873c6a505f019150ede841e75c3f9e91d808adc6a3c4162df9596ff6a0a3`.

| Attempt | Cold total CPU s | Warm total CPU s | Foreground read failures | Heartbeat outcome | Exit |
| --- | ---: | ---: | ---: | --- | ---: |
| Baseline 1 | 42.13 | 40.78 | 0/108 | No deadline | 0 |
| Baseline rerun | 44.91 | 42.49 | 0/108 | Connection closed during teardown | 101 |
| Final 1 | 22.17 | 27.35 | 0/108 | No deadline | 0 |
| Final 2 | 34.15 | 47.88 | 0/108 | No deadline | 0 |

The instrumented operations account for 94.7–96.3% of baseline CPU
and 98.5–98.9% of final CPU across these windows. The final attempts
both completed normally with 431 heartbeat RPC completions across the
four windows. The second warm window spent more total CPU than the baseline
windows. Team list Prepare used more CPU in that run despite
decoding fewer Events. The largest increases were in several
unchanged read and background paths. Task wait and Team list
Execute both used less CPU in every final window. The
fixture did not reproduce a seat outage. It cannot establish that
CPU saturation alone caused the earlier deployment's heartbeat loss.

The tables show the range of completed calls, decoded Event rows
and exclusive CPU seconds. They exclude the co-loaded baseline and
both pilots. Returned SQL rows and the database's own CPU differ
from decoded Event rows and the Server CPU. This trial did not
profile PostgreSQL query plans.

### Cold

| Operation | Baseline calls / Events / CPU s | Final calls / Events / CPU s |
| --- | ---: | ---: |
| Task wait Execute | 72 / 3,166,873–3,166,874 / 10.685–13.201 | 72 / 75,406–113,100 / 0.446–0.593 |
| Open Report reader | 12 / 452,400 / 1.146–1.483 | 12 / 452,400 / 1.076–1.695 |
| Team list Prepare | 18 / 678,618 / 1.852–2.113 | 18 / 377,010 / 1.187–1.951 |
| Team list Execute | 18 / 1,440,018 / 4.024–4.066 | 18 / 42,300–154,301 / 0.349–0.686 |
| Task wait Prepare | 12 / 452,400 / 1.189–1.473 | 12 / 452,400 / 1.222–1.980 |
| Task read Execute | 9 / 678,618 / 2.368–2.567 | 9 / 678,618 / 2.149–2.662 |
| Task list Execute | 18 / 678,618 / 2.365–2.764 | 18 / 678,618 / 2.034–2.891 |
| Task list Prepare | 18 / 1 / 0.262–0.324 | 18 / 1 / 0.316–0.623 |
| Task read Prepare | 9 / 339,309 / 0.917–1.001 | 9 / 339,309 / 0.955–1.243 |
| Team show Execute | 9 / 339,309 / 1.497–1.645 | 9 / 339,309 / 1.364–1.722 |
| Team show Prepare | 9 / 339,309 / 0.990–0.992 | 9 / 339,309 / 0.934–1.139 |
| Progress Execute | 1 / 37,700 / 0.092–0.133 | 1 / 0–37,700 / 0.078–0.298 |
| Progress Prepare | 1 / 37,700 / 0.072–0.099 | 1 / 37,700 / 0.096–0.178 |
| Deferred Delivery scan | 79–81 / 2,035,851 / 7.311–8.280 | 88–99 / 2,262,059–2,488,263 / 6.617–10.585 |
| Cancellation scan | 50–51 / 1,017,924 / 3.148–3.912 | 51–54 / 1,017,924 / 2.722–4.785 |
| Ordinary reoffer scan | 79–84 / 113,100 / 0.269–0.308 | 88–99 / 113,100 / 0.304–0.598 |
| Message notice scan | 54–56 / 0 / 0.011 | 55–58 / 0 / 0.009–0.013 |
| Message sweep | 0 / 0 / 0.000 | 0 / 0 / 0.000 |
| Report-body purge | 0 / 0 / 0.000 | 0 / 0 / 0.000 |
| Ledger reader renewal | 3 / 0 / 0.001 | 3 / 0 / 0.001–0.002 |
| Worker heartbeat | 108 / 0 / 0.028 | 108 / 0 / 0.022–0.035 |

### Warm

| Operation | Baseline calls / Events / CPU s | Final calls / Events / CPU s |
| --- | ---: | ---: |
| Task wait Execute | 72 / 3,166,957–3,166,958 / 11.189–11.778 | 72 / 188,509 / 0.793–1.344 |
| Open Report reader | 12 / 452,412 / 1.265–1.311 | 12 / 452,412–452,413 / 1.146–2.237 |
| Team list Prepare | 18 / 678,636 / 1.953–2.010 | 18 / 339,318–414,722 / 1.304–3.071 |
| Team list Execute | 18 / 1,440,036 / 3.666–3.780 | 18 / 0–37,702 / 0.210–0.672 |
| Task wait Prepare | 12 / 452,412 / 1.342–1.418 | 12 / 452,412 / 1.100–2.167 |
| Task read Execute | 9 / 678,636 / 2.412–2.993 | 9 / 678,636 / 2.518–4.798 |
| Task list Execute | 18 / 678,636 / 2.577–2.658 | 18 / 678,636 / 2.685–4.749 |
| Task list Prepare | 18 / 1 / 0.249–0.260 | 18 / 1 / 0.380–0.714 |
| Task read Prepare | 9 / 339,318 / 0.937–0.981 | 9 / 339,318 / 1.006–2.599 |
| Team show Execute | 9 / 339,318 / 1.561–1.885 | 9 / 339,318 / 1.474–3.146 |
| Team show Prepare | 9 / 339,318 / 0.976–0.979 | 9 / 339,318 / 1.069–2.585 |
| Progress Execute | 1 / 0 / 0.031–0.043 | 1 / 0 / 0.041–0.081 |
| Progress Prepare | 1 / 37,701 / 0.103–0.106 | 1 / 37,701 / 0.091–0.143 |
| Deferred Delivery scan | 82–85 / 2,035,907–2,186,712 / 7.176–7.384 | 62–98 / 1,583,483–2,488,330 / 9.002–12.169 |
| Cancellation scan | 48–53 / 904,848–942,550 / 3.198–3.602 | 41–54 / 754,039–1,017,951 / 4.067–6.530 |
| Ordinary reoffer scan | 82–84 / 0 / 0.017–0.019 | 63–98 / 0 / 0.020–0.025 |
| Message notice scan | 55–58 / 0 / 0.010 | 42–61 / 0 / 0.011–0.012 |
| Message sweep | 0 / 0 / 0.000 | 0 / 0 / 0.000 |
| Report-body purge | 1 / 0 / 0.000 | 1 / 0 / 0.000–0.001 |
| Ledger reader renewal | 3 / 0 / 0.002 | 3–4 / 0 / 0.002–0.003 |
| Worker heartbeat | 108 / 0 / 0.025–0.026 | 107–108 / 0 / 0.028–0.037 |

## Decision

The targeted reads can use the existing weighted cache. Read credentials
and the visible sequence from the current database snapshot, then use
only a committed prefix that fits that snapshot. Read and replay any
suffix in the same transaction. A missing or newer cached prefix
requires a full read. The directory still checks the current
placements and owner scope against the rows visible to that request.
Held waits still confirm the live observation and Task permissions
before exposing Report metadata or content. The open-wait checkpoint
uses the same Event order and proof fields across the cached prefix and
suffix.

A reader only publishes a complete, validated prefix after a cold or
fallback read. It does not rewrite cached history to publish a small
suffix. It holds no Ledger writer fence and takes no cache reference
across SQL waits. A writer can temporarily take a prefix out of the
cache, and readers in that interval still fall back. On a retained
prefix and unchanged visible sequence, the tests measure zero Event
reads. Under the concurrent 80,000-Event workload, some requests
still read entire histories. These misses account for the remaining
Event reads on the affected paths.

The shared SQLite and PostgreSQL contracts hold an old snapshot open
while another transaction moves the seat and ends the Team. They
check the suffix read, the old snapshot against a full read, rejection
of the old placement in a current snapshot, and rejection after closure.
A stale snapshot cannot replace the newer cache entry. The original
discovery regression also checks that ended Teams are excluded.

The Storage and Application suites passed 156 tests with 48 ignored
in the default run. The focused CLI round trip passed on SQLite and
PostgreSQL 19. The PostgreSQL CLI SQL budget passed all three fixture
configurations without changing the budget. Both Storage contracts
passed on PostgreSQL 19. The explicit 71,091-Event directory trial
passed on both backends. Its Prepare/Execute row counts changed from
30,780 / 101,871 to 30,780 / 34,233 in a cold run. The existing
baseline correction was included to exclude the already ended Team
from the Prepare count. Clippy passed for Storage and Application.

All disposable PostgreSQL instances were stopped and verified. The
builds, source copies and database data were removed. The originals
were retained.

## Revisit conditions

If wait or directory CPU rises again, use these same two inputs and
request schedules. Check cache misses and then database CPU as separate
metrics. After the rollout removes the legacy recovery paths, repeat
the workload to see whether their residual Server CPU remains.

## Shared-reader writer follow-up

### Preregistration

Keep an authorized Task wait snapshot open across a Progress
submission by the assigned Member. Seed 37,700 Events before
warming the prefix, then commit one Progress from a separate
Storage instance so the measured writer must extend that prefix.
Use the same placement, Task, SQL paths, successful output and
full replay check in both arms. The primary outcomes are copies
of previously decoded Events under the writer fence, history SQL
statements, and decoded Event rows. Require zero copies on the
measured writer. Measure fence hold from acquisition through
transaction completion using the existing writer timer in the
test build. Use release binaries, isolated databases, two runtime
threads, and a quiet timing slot. Use an A/A pair and matching
baseline/candidate pairs in alternating order. Keep failed attempts
and compare wall-time shifts against the observed A/A spread.

### Fixture and decision rule

The test exercises the real Member wait storage entry and its
authorized read callback. It holds the callback open while the
assigned Member commits Progress through the same Storage instance.
A second Storage instance commits a prior Progress to force a
one-row suffix. Both snapshots are checked against expected Events
and full replay. The pointer comparison checks that the new prefix
shares the first decoded Event with the retained reader.

The baseline is `ff467d76`, which adds the test-only probe to the
`db3e7916` behavior. The candidate is `2fc7012d`. The test records
each clone of a stored Event and the baseline records each shared
history copy at the old copy-on-write site. The timed hold includes
this test instrumentation. In particular, the baseline has a
per-Event count update when copying. Treat the time comparison as
descriptive and use copied Events and history SQL for the decision.
On the candidate the chunk handles and the Run projection retain
their own copy-on-write behavior. The Event payloads are shared.
Small groups of at most 1,024 tail Events can be consolidated after
the writer has finished. Eviction prefers histories whose committed
projection has ended before applying the existing weight and age
ordering.

Two initial SQLite setup attempts stopped before a valid sample.
The first used an invalid Task fixture. The second did not enable
WAL, so the held read blocked SQLite's commit. The valid structural
trials used file-backed SQLite with WAL and the identical 37,700-Event
input.

### Structural result

On SQLite, the baseline copied 37,700 previously decoded Events in
one writer-held copy. The candidate copied zero and the new
committed prefix shared the original Event allocation. Both read
one Event with one history SQL statement. The unpaired debug holds
were 5,949 and 2,596 microseconds, respectively. The release runs below supply structural counts. The SQLite default suite
retains a small overlap test that checks zero copies and an older
snapshot's contents. Separate tests assert ended-first eviction and
unchanged order after chunk consolidation.

### Excluded hold-time comparison

Run the test with `cargo test --locked --release -p azami-storage
--lib shared_history_overlap_postgres -- --ignored --nocapture` on
an empty local PostgreSQL database marked disposable. The comparison
used PostgreSQL 19.0, Rust 1.100.1, Linux x86-64, two Tokio worker
threads, and one fresh database per sample. All six runs overlapped a shared tool build that the queue status did not show.
One-minute host load was 9.50 before and after the series (64269819c). Baseline binary
SHA-256 was
`e9326fbbabd5260d6f6ad5b9b73958e13f8f918c76b2cb15b23274ee97337a65`.
Candidate binary SHA-256 was
`71bbc7275bc3f09008f21ab4dc00282cd4ce69ff4cbad5f9439c6d42dd9f2937`.

| Ordered sample | Arm | Whole copies | Copied Events | History SQL / decoded Events | Hold ms |
| --- | --- | ---: | ---: | ---: | ---: |
| A/A 1 | Baseline | 1 | 37,700 | 1 / 1 | 15.372 |
| A/A 2 | Baseline | 1 | 37,700 | 1 / 1 | 21.610 |
| A/B 1 | Baseline | 1 | 37,700 | 1 / 1 | 20.230 |
| A/B 2 | Candidate | 0 | 0 | 1 / 1 | 5.284 |
| B/A 1 | Candidate | 0 | 0 | 1 / 1 | 8.079 |
| B/A 2 | Baseline | 1 | 37,700 | 1 / 1 | 26.752 |

All six samples succeeded and supply deterministic copy and query
counts. The table retains the excluded hold times. There is no accepted
quiet-host timing comparison. The adoption criterion is the elimination of stored Event
copies without changing results or history SQL counts. The
[normalized journal](fixtures/committed-history-reads/shared-writer-overlap.txt)
includes each original's SHA-256. Contact the maintainers with the
checksum to obtain a full original.

The default Storage and Application suites passed 159 tests with
50 ignored. The Server suite passed 98 tests with seven ignored.
The six explicit PostgreSQL contracts passed with their existing
expectations, including rollback, discovery, directory, Message
storage, and delivery fencing. The larger directory trial matched
the SQLite counts. Clippy passed for Storage and Application. The
large overlap trials are opt-in and were verified outside the
PostgreSQL CI selection. The ordinary SQLite overlap test remains
in the default suite.

The PostgreSQL instances were stopped. Disposable source, database
directories and builds were removed after the journals had been
preserved.

### Tail traversal follow-up

Compare the contiguous history in `ff467d76` with the chunked
history in `0aa4da55` using the same isolated PostgreSQL overlap
fixture. Start with a warmed prefix of 37,700 Events and retain
the two Progress events from the overlap fixture. Append Progress
through the normal write entry, one Event at a time. Sample after
0, 32, 1,024, and 4,096 further writes. For each sample, read just
the last Event first with a one-row SQL suffix and then after
refreshing the committed prefix. Count cached chunks, examined
nonempty slices, partition searches, returned Events, and decoded
SQL rows. This follow-up compares structural counts. No latency or
throughput conclusion is planned.

The [test overlay](https://github.com/Miraius-LLC/azami/blob/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/storage/fixtures/committed-history-reads/tail-traversal.ts)
is applied with Bun in a disposable checkout. Pass `contiguous` at
`ff467d76` or `chunked` at `0aa4da55`, then run the existing
`shared_history_overlap_postgres` trial in release mode on a fresh,
isolated PostgreSQL 19 database. The chunked overlay instruments the
actual `HistoryEvents::after` filter and partition search. The
contiguous overlay uses the original cursor loop's two slices and
partition searches. These counts describe cursor traversal. They
exclude authority verification and checkpoint proof reconstruction.

Both PostgreSQL 19.0 arms succeeded on Linux x86-64. The release
test binary hashes were
`8714622ed160f5041821014eaff3b4e5c5eae8e4d6461d4446dd9b8c380656c9`
for contiguous history and
`5f561bf979e43c016d9b25c95d550f82d595b45095baed14b459be5c652a8bed`
for chunked history. The [numeric journal](fixtures/committed-history-reads/tail-traversal.txt)
includes the SHA-256 of both original outputs.

| Additional Progress Events | Total Events | Cached chunks with a suffix / warm | Nonempty slices examined with a suffix / warm | Partition searches with a suffix / warm |
| ---: | ---: | ---: | ---: | ---: |
| 0 | 37,702 | 2 / 3 | 3 / 3 | 1 / 1 |
| 32 | 37,734 | 3 / 4 | 4 / 4 | 1 / 1 |
| 1,024 | 38,726 | 34 / 35 | 35 / 35 | 1 / 1 |
| 4,096 | 41,798 | 68 / 69 | 69 / 69 | 1 / 1 |

The contiguous arm kept one cached slice and partitioned both the
prefix and suffix slices at every milestone, including the empty
suffix in warm reads. Both arms issued one history SQL statement
per sampled read, decoded one Event with a suffix and zero when
warm, and returned exactly one Event.

The chunked cursor checks every cached chunk's last sequence. The
41,798-Event warm read inspected 69 occupied chunks and the empty
suffix slot, and searched only the one chunk containing the sought
Event. The 1,024-Event compaction bound is a maximum per operation.
A chunk with 32 Events remains eligible to merge with other small
chunks. The number measured here depends on the initial bulk prefix
and the following single-Event writes. The trial establishes the
linear header traversal with these inputs. It does not establish a
production maximum or CPU cost. Keep the current path while this
cost has no separate CPU evidence.

The disposable PostgreSQL instance stopped. Source, database data,
and build artifacts were removed. The original outputs were retained.

## Routine Member read follow-up

Compare `a7c98f86` and the candidate using the same Member CLI fixture
and a disposable PostgreSQL 19 database per arm. Seed a Team with
37,700 inert Message Events and a Task with a Result. Warm the Team,
then issue `team show`, `task list`, `task read`, `team list`, and
`task close` in that order, using the existing verified pane and Worker.
Count PostgreSQL statements and Event rows decoded in each RPC.
Report Prepare separately from Execute and report transaction exchanges
separately from SELECT, DML, and other SQL statements. The primary
criterion is that a warm command decodes no unchanged history for
the targeted read stages. A second run appending one committed Event
between requests checks visibility and suffix reads. SQLite and
PostgreSQL contract tests compare authorization and results against full
replay across reseating, Team end, eviction, and invalid history. This
follow-up measures work counts only.

The [overlay](https://github.com/Miraius-LLC/azami/blob/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/storage/fixtures/committed-history-reads/routine-counts.ts)
extends the existing `postgres_member_cli_round_trip_budget` fixture.
Use the [runner](https://github.com/Miraius-LLC/azami/blob/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/storage/fixtures/committed-history-reads/run-routine-counts.sh)
with a disposable, separately overlaid checkout per revision, a scratch
directory, and a PostgreSQL 19 binary directory. Run the overlay from
the checkout root with Bun. Compare `a7c98f86` and `d0d0a6b5` using the
same Linux x86-64 host and Rust 1.100.1 debug build with debug symbols
disabled. The fixture uses a 20-second CLI deadline and an 8 MiB test
thread stack in both arms. One completed warm sample and one completed
append sample ran per arm. There was no repeated A/A or time comparison.

The first attempt stopped at the disposable database guard because the
runner omitted the marker. Two subsequent baseline attempts stopped
during fixture setup. The first attempted to report before the
fixture's complete Task setup, and the second used a Message actor
absent from this Team. The final overlay uses the existing fixture's
completed Task and seated Message actor. There were no failed commands in
the four completed samples.

| Member CLI command | Warm SQL statements, baseline → candidate | Warm decoded Events, baseline → candidate | After one append, SQL statements, baseline → candidate | After one append, decoded Events, baseline → candidate |
| --- | ---: | ---: | ---: | ---: |
| `team show` | 6 → 6 | 75,414 → 0 | 6 → 6 | 75,416 → 1 |
| `task list` | 7 → 7 | 75,408 → 0 | 7 → 7 | 75,412 → 1 |
| `task read` | 10 → 10 | 150,828 → 0 | 10 → 10 | 150,840 → 1 |
| `team list` | 5 → 5 | 75,414 → 0 | 5 → 6 | 75,422 → 1 |
| `task close` | 12 → 12 | 37,707 → 0 | 12 → 12 | 37,715 → 1 |

The [numeric journal](fixtures/committed-history-reads/routine-counts.csv)
separates the authorization and body instrumentation and lists COMMITs
separately. Each successful COMMIT also has an implicit BEGIN. The
`team list` Prepare found and decoded the one new Event via one extra
suffix statement, then Execute used the advanced prefix. The
`task close` probe includes both the authority check and the existing
write. Candidate selection and boundary SQL can still examine metadata
or return the cached boundary marker. The Event counter measures calls
to the decoder, excluding that marker. The existing CLI budget fixture
uses a Team name and issues `task read` immediately after recording
the Result. The Prepare resolves the Team and visible sequence in one
statement and reads the Result suffix in the next. That exact statement
budget changes from 10 to 11.

Each read confirms its current placement and credential in its own
snapshot. A prefix newer than the snapshot falls back to its visible
history. A read can advance the prefix from a validated suffix, while a
writer keeps the previous committed prefix visible and publishes its
own changes only after commit. The shared contract compares the
result to full replay on both database backends after publication,
reseating, Team end, and eviction. A persisted invalid Event still
fails validation.
