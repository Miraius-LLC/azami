+++
[[trials]]
date = "2026-12-16"
topic = "storage"
trial_kind = "latency"
title = "Measure full Team history and reuse the Execute read snapshot"
status = "Adopted"
reason = "Three Team-scoped reads each save one full history and four SQL exchanges. Both candidate cohorts had lower medians with unchanged request and lock counts."
anchor = "results"

[[trials]]
date = "2026-12-16"
topic = "storage"
trial_kind = "latency"
title = "Compare Execute with the initial candidate archive"
status = "Stopped"
reason = "The source copy omitted the product patch. Both arms ran the baseline implementation."
anchor = "wrong-source"
revisit_when = "Verify changed sources in the release archive, then rerun the four cohorts and require one fewer history on each eligible path."
+++

# Full Team history and the Execute read snapshot

> Historical fixture source at `0f062f052`: [`docs/experiments/storage/fixtures/one-snapshot-execute-read`](https://github.com/Miraius-LLC/azami/tree/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/storage/fixtures/one-snapshot-execute-read).

## Preregistration

Use product baseline `d04231f8`, PostgreSQL 19 on disposable loopback
TCP, release builds, and the [census fixture](../cli/startup/all-commands-census.md).
Seed one 11,800-Event Team with the same 24 registrations per Node,
three Worker peers, and synthetic observations. Use isolated archives
for measurement hooks. Record binary and fixture checksums, platform,
versions, and shared host load. Acquire the shared resource slot.

First, measure a single full-range PostgreSQL query on a warmed
connection in the same read snapshot for paired observations. Keep
12 pairs after one warm-up. Compare normal binary-row fetching with
PostgreSQL execution and binary serialization measured by EXPLAIN
ANALYZE. Treat fetch time subtracting the paired PostgreSQL execution
and serialization as a transfer and driver residual. Measure typed
row and Event decoding and Formation replay separately in the same
release process. Count rows and PostgreSQL DataRow bytes per Event
kind. Include validation of seating envelopes in decoding. Preserve
absolute timings and distinguish any residual from direct measurement.
Use the result to assess incremental reads, narrower projections,
and replay changes. These options are outside this implementation.

Then compare baseline and candidate using the same census arguments,
synthetic input and 11,800-Event seed. Use fresh databases with three
connected peers, one warm-up and 12 serial samples per command per
cohort, in baseline, candidate, candidate, baseline order. Inspect
Team show, Task list, Task read, satisfied Task wait and Member show.
Count full histories and rows, SQL, RPCs and connections. Compare wall
medians and maxima and use the two baseline runs for ordinary spread.
Keep the same authorizations, proof consumption, terminal Team and
late Receipt visibility. An eligible Execute should read one fewer
full history with unchanged RPC count. Preserve a separate wait
snapshot after any hold. Keep failures and exclusions in the record.

## Conditions

The initial revision is `d04231f8`. The census record and fixture from
`911830a2` were merged as measurement inputs. Product measurements
used isolated release archives with the fixture overlay. The
[fixture directory](fixtures/one-snapshot-execute-read/)
contains instructions, source, measurements and checksums.
The comparison keeps the census cases for the affected routes and
the startup control. It adds Team-scoped Member show
beside implicit Member show. Commands that depend on setup Reports
use the same arguments and prerequisites as the census. The broader
census's writes are omitted from the timed group.

An initial profile build rejected the fixture's dynamic EXPLAIN SQL.
The fixed probe prepends a static EXPLAIN clause to the production
statement and supplies parameters through SQL bindings. Its successful
measurement is recorded below.

<a id="wrong-source"></a>

### Initial comparison fixture

The first four cohorts ran successfully. The tool applying the
candidate patch inside a nested archive skipped the product paths.
The executed history counts confirmed that both arms behaved like
the baseline. The
[initial logs](fixtures/one-snapshot-execute-read/evidence/wrong-source/)
are preserved as a stopped comparison. The replacement archive copied
and compared each changed source before building. The final
comparison uses fresh databases and repeats the complete order.

## Results

### Full history on PostgreSQL 19

The profile timed [the production range query](../../../packages/storage/src/ledger.rs#L4207)
after seeding the Team. History size stayed at 11,800 rows across the
12 pairs. Each pair used the same open read snapshot and alternated
which query ran first. The three Worker peers were enrolled and
connected. Their Delivery subscriptions were started only in the
CLI comparison. The arm64 host used 18 logical CPUs, PostgreSQL
19.0 and Rust 1.100.1. One-minute load at the profile boundaries
was 45.53–46.22.

| Stage | Median ms | Min–max ms |
| --- | ---: | ---: |
| PostgreSQL executor, excluding binary serialization | 1.317 | 1.088–1.489 |
| PostgreSQL binary serialization | 3.162 | 2.839–5.536 |
| Transfer and driver residual | 8.222 | 4.398–14.508 |
| Typed row decode | 4.184 | 3.781–6.836 |
| Event decode and seating envelope validation | 4.737 | 4.580–6.399 |
| Combined row and Event decode | 8.979 | 8.459–13.008 |
| Formation replay | 2.776 | 2.630–8.946 |
| Staged end-to-end read, decode and replay | 25.658 | 21.197–37.139 |

The transfer estimate subtracts the paired PostgreSQL execution
time, including binary serialization, from raw row fetch time.
It includes driver framing and scheduling. EXPLAIN ANALYZE
also adds executor instrumentation. The fixture separates
typed decode from fetch so they can be timed, although they can
overlap in the production fetch. Medians were computed per stage,
so their sum can differ from the median of the total.
[PostgreSQL EXPLAIN documentation](https://www.postgresql.org/docs/19/sql-explain.html).

| Event kind | Rows | PostgreSQL DataRow bytes |
| --- | ---: | ---: |
| assignment_reported | 11,551 | 3,861,455 |
| delivery_registered | 72 | 38,706 |
| assignment_issued | 74 | 29,110 |
| assignment_closed | 60 | 16,124 |
| Other Event kinds | 43 | 16,541 |
| Total | 11,800 | 3,961,936 |

The bytes are the binary projection plus DataRow framing from the
fixture. Report metadata accounts for 97.9% of rows and 97.5% of
bytes. The seed uses a long series of Progress Events, so these
fractions describe the fixture's composition. This payload contains
no Report bodies. The EXPLAIN run reports about 3,812 KiB of binary
output before the complete wire framing.

Incremental reading is the most relevant later experiment because
it could reduce both transferred rows and decoding. It needs a
verified prefix under the reader's current snapshot. Narrowing the
projection deserves a separate experiment for a read that can
prove it uses fewer fields. The full replay contract still needs
Event facts for placement, Tasks and Receipts. Optimizing replay
alone affects a smaller observed part of the total. No incremental,
projection, or replay alternative was prototyped.

#### Sensitivity to the Event mix

Holding the 249 other Events and their 100,481 bytes fixed, halving
the number of synthetic report Events gives about 6,025 rows and
2.03 MB per full read. Keeping a quarter gives about 3,137 rows and
1.07 MB. Those are 51% and 27% of the original byte count. This
estimate keeps each kind's measured mean row width and predicts
work, with no timing extrapolation.

The report Events average 334 bytes per row, compared with 404
bytes for all other Events in this fixture. At a fixed Event count,
replacing reports with this mix of other Events could increase
transfer while leaving the number of rows to decode unchanged.
One fewer full read still saves a complete pass. The gains from
reading only new Events depend on the retained history and the
tail size. The gains from narrower projections depend on which
columns can be omitted. Replay improvements need a fresh profile
when the mix changes, since different transitions do different work.

### Execute comparison

The four arms completed 336 timed invocations, 12 per case and arm,
and 28 warm-ups. All process exits were successful. The two base
cohorts bracket both candidate cohorts. The table gives median
and maximum wall time in milliseconds. SQL totals use the census
convention of one inferred BEGIN per logged transaction completion.
Full histories include both grouped and range reads.

| Command | Baseline 1 ms | Candidate 1 ms | Candidate 2 ms | Baseline 2 ms | Full histories | SQL | Connections / RPCs | Writer locks |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| team show | 106.9 / 148.2 | 58.3 / 91.4 | 58.1 / 99.3 | 80.2 / 120.9 | 3 → 2 | 13 → 9 | 1 / 2 | 0 |
| task list | 71.7 / 135.2 | 45.8 / 106.4 | 47.4 / 100.2 | 65.5 / 93.3 | 3 → 2 | 15 → 11 | 1 / 2 | 2 |
| member show (Team specified) | 84.2 / 149.7 | 59.8 / 64.4 | 55.1 / 64.6 | 78.2 / 150.3 | 3 → 2 | 15 → 11 | 1 / 2 | 2 |
| member show (implicit) | 92.0 / 140.9 | 80.7 / 83.1 | 77.4 / 114.2 | 80.6 / 142.2 | 3 | 15 | 1 / 2 | 2 |
| task read | 93.3 / 343.3 | 82.8 / 87.2 | 82.1 / 138.8 | 82.8 / 128.4 | 4 | 20 | 1 / 2 | 2 |
| task wait (ready) | 112.7 / 213.3 | 102.3 / 148.5 | 99.6 / 135.9 | 103.0 / 162.3 | 5 | 24 | 1 / 4 | 2 |
| --version | 10.3 / 33.7 | 9.6 / 16.1 | 8.7 / 10.7 | 9.2 / 36.4 | 0 | 0 | 0 / 0 | 0 |

All three scoped forms read one fewer history and approximately
11,800 fewer Event rows per command. Execute now restores the Team
once for those forms. Preparation still restores it independently.
Each command saves four SQL exchanges at the same RPC and lock count.
The median of even the slower candidate arm beat the faster baseline
arm by 21.9 ms for Team show, 18.1 ms for Task list, and 18.4 ms for
scoped Member show. Baseline repeat spread was 26.7, 6.2 and 6.0 ms
respectively. The Team show timing therefore has less separation
from ordinary variation than its structural count. Shared load at
the boundary readings fell from 41.50 to 34.50. The unchanged
control paths also shifted. These measurements identify work removed
directly and provide a lab latency range.

All disposable databases stopped. The fixture's Server and Worker
streams ended and its synthetic CLI settings were removed. Numerical
originals, binary hashes and load are kept under
[comparison evidence](fixtures/one-snapshot-execute-read/evidence/).

## Decision

Reuse the proof consumption and authorized read snapshot for an
explicitly selected Team with a single placement. Team show keeps
its read-only snapshot, while Task list and Member show preserve
their writer fence. Storage checks Worker registration, current
role and binding, the placement Event and Team state in the same
transaction as the returned history. It verifies the matching
placement set and checks live observation before the single-use
proof is consumed. Show and List retain their final live observation
check before returning the response.

Implicit selection still revalidates the complete set of current
seats across Teams. Task read retains its separately authorized
body read, and Task wait opens a reader before a later batch can
produce results. The measured controls cover these routes. This
change keeps their separate snapshot boundaries.

The product change adds 74 Rust lines and removes 14, excluding
tests. The relevant changes are in
[Execute's scope handling](../../../apps/server/src/workers/formation_entry.rs#L1050)
and [Storage's history read](../../../packages/storage/src/ledger/member_entry.rs#L415).
The concurrent Message work adds its match arm at the beginning of
the same Execute match. Integrate that arm alongside the view-specific
scope change. The Message handlers and payload scope are outside this
change.

The SQLite and PostgreSQL Member discovery contract verifies a
consumed proof, a Team that ends, a Worker revoked before the read,
and a seat that moves away and returns with a different placement
Event. The CLI smoke test verifies that a seated coordinator can
read late Receipts for an ended Team. It also checks that the
returned receipts are restricted to the late ones. The PostgreSQL
round-trip budget enforces the smaller Team show and Task list
statement and transaction counts. The named Team authority and
write-versus-revocation PostgreSQL tests passed.

The later SQLite storage suite had 53 passes. The Server suite
had one 78-pass run. Two other runs failed in
`an_unpublished_notice_does_not_interrupt_admitted_task_input` at
the fixture's Message polling read with `Ledger(Read)`. The
baseline Server control completed with 78 passes. The cause of
the intermittent Message fixture error remains undetermined.
This test does not exercise Execute's shared-formation read path.

Two early debug CLI smoke runs overflowed the default test stack.
In a release qualification both reached the late-Receipt check,
which initially used the wrong JSON path. The assertion now checks
the single Member context before inspecting its receipt array.
The final CLI checks passed with an 8 MiB test stack and with
the default stack on both backends. The baseline SQLite control
also passed at the default stack. Formatting, Clippy, documentation, generated indexes and the
evidence SHA-256 checks passed.
The workspace-wide suite was outside this run.

## Revisit conditions

Repeat the same read on a production-shaped mix before narrowing
the Event projection. Try an incremental range only if it preserves
same-snapshot prefix verification and yields direct savings in
transferred bytes and decode cost. Test both databases with stale
authority, rollback, seat reassignment and late Receipts before
reusing any state outside a single snapshot.

## Authorization review follow-up

A separate comparison used the same 11,800-Event seed on release
builds of d04231f8 and 2bf9a76d. Scoped Task list returned identical
JSON bytes. Scoped Team show matched after normalizing the
loopback server port in next commands, generated Node IDs while
preserving their identity relationships, and observation receipt
times and ages while preserving their presence and types.
[Comparison checksums](fixtures/one-snapshot-execute-read/evidence/scoped-json-comparison.txt)
and [procedure](fixtures/one-snapshot-execute-read/README.md#compare-scoped-json).

The new Server contract passed on SQLite and PostgreSQL. It issues
a Task list preparation with one implicit seat, seats the same
binding in a second Team and verifies rejection of the old proof.
A preparation pinned to the original Team still returns one inbox.
Another Server transport with its own storage pool then revokes
the Worker. The first transport retains its live observation and
the original Team's returned ledger Events are identical. Both open
scoped proofs are rejected by the
first Server. [Server contract](../../../apps/server/src/workers/formation_entry.rs#L1807).

For implicit selection, Execute still compares the complete
current placement set, including role, placement Event and
ended state. The optimized path applies only to a resolved Team
and rechecks Worker registration and the placement in the
snapshot that supplies the response. The paired SQLite and
PostgreSQL storage contract rejects a seat that moved away and
returned to the same role and binding with another placement
Event. The CLI smoke checks on both backends confirm that the
ended Team's coordinator can see late Receipts and that its
ordinary Member cannot. [Placement contract](../../../packages/storage/src/ledger/member_discovery_tests.rs#L898)
and [late Receipt CLI check](../../../apps/azami/tests/cli_smoke.rs#L10045).

Task list and Team show use the current placement and command
authorization to construct the view. Execute performs the final
Worker observation check before returning. Task read and wait
keep their independent body transaction, which checks current
Worker registration, seat, Task authorization and the body
retention cutoff before releasing any body. They use their
existing authentication and observation paths.
[Execute](../../../apps/server/src/workers/formation_entry.rs#L1059)
and [body transaction](../../../packages/storage/src/ledger/member_entry.rs#L444).
