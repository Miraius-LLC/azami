+++
date = "2026-12-23"
topic = "storage"
trial_kind = "diagnosis"
title = "Separate Ledger reader renewal writer and commit time"
status = "Adopted"
reason = "Unchanged SQLite renewals omit one activation statement. Four-reader median hold fell from 0.989 to 0.426 ms in the confirmation, with one sync per renewal on both revisions."
revisit_when = "Use the same two CLI smoke cases and the reader registry renewal workload with paired baseline samples."
+++

# Separate Ledger reader renewal writer and commit time

## Preregistration

Baseline `cbdcddb0d7ae5af05968940cbb31070e902df0d5`. Time the two
`cli_smoke` cases that run Member reports and Role additions on SQLite WAL
and PostgreSQL 19. Keep each case's real subprocesses, deadlines,
assertions and normal case concurrency. Track Member credential
preparation, command append, reader renewal and cancellation discovery.
Separate writer acquisition, work before COMMIT, and the COMMIT call.
For renewal also time the database clock, expiry update and activation
work. Measure SQLite sync with an isolated syscall probe and PostgreSQL
WAL sync in a disposable service. Keep sync time separate from COMMIT
rather than adding it to total elapsed time.

For an A/A control and A/B comparison, register one or four readers
whose advertisements are unchanged and whose leases are current. Use
the real `LedgerReaderLease::renew` on a freshly migrated database. Use
5 warmups and 48 measured calls per cohort. Run two baseline cohorts
before and two paired candidate cohorts in the opposite order. Use the
same WAL and sync settings. Also check that expiration still enables
pending Event versions and that formerly incompatible readers still
cannot rejoin afterward.

The first hypothesis to test is that repeated activation work is
unnecessary on SQLite when the live advertisement set stays the same.
Count eliminated SQL and verify semantic equivalence before choosing a
change. If the observed delay is in COMMIT or sync, compare that cost
separately and avoid attributing the full stall to activation. Report
timings in microseconds or milliseconds and keep raw samples and
failed trials.

Before collecting comparative samples, exclude pilot renewals that
landed in the same database clock millisecond and could leave the SQLite
expiry value unchanged. Start each subsequent sample at least 3 ms
after its predecessor, outside all timed intervals. The lease policy
and actual renewal operation are unchanged.

## Conditions

The macOS arm64 host used the bundled SQLite engine on local APFS
with WAL and FULL synchronous mode. PostgreSQL 19.0 used the
`postgres:19` CI image in a separate, disposable aarch64 Linux
container. The service used `fdatasync`, with I/O and WAL I/O
timing enabled. The test cases used independent databases. The
release Server, Worker credentials and Ledgers were outside the
fixture.

A temporary Rust probe recorded the production writer acquisition
timer, the work after acquisition, and SQLx completion separately.
Acquisition does not include pool checkout. Work is wall time for
SQL and application validation within the transaction. The renewal
probe timed the clock query, expiry UPDATE and activation path
individually. The SQLite sync probe interposed ordinary `fsync`
only. A positive control issued one `fsync` against a scratch
file and observed one successful forwarded call. Sync time is
inside the measured COMMIT interval. PostgreSQL WAL sync is the
difference in `pg_stat_io` client-backend WAL counters across an
entire isolated cohort. It includes fixture preparation and
background operations belonging to the cohort and cannot be
assigned to one COMMIT from these counters.

The first probe build failed on two test-only writer constructor
calls. The next PostgreSQL setup correctly refused the missing
disposable-service marker before opening a connection. The first
SQLite pilot showed that renewals within the same clock millisecond
could coalesce the writes. The comparison below uses the timed
spacing registered above. An initial CLI wrapper inherited the
SQLite probe into a system utility after both PostgreSQL cases had
exited. The entry points completed, and the comparison runner
subsequently scoped the probe to the SQLite processes only.

## Results

### Original slow cases

The original macOS run recorded the following lower bounds around
two SQLite fixtures. Neither fixture was a production Ledger.
The raw records contain no completed COMMIT or sync observation
for the timed-out operations.

| Operation | Writer acquisition | Writer hold or SQL |
| --- | ---: | ---: |
| Member credential snapshot for Delivery abandonment | At least 1,195 ms | Never observed holding |
| Reader renewal in the same fixture | Not measured | Held at least 1,714 ms |
| Task cancellation append in the other fixture | Not measured | Held at least 1,175 ms |
| Cancellation discovery in that fixture | Not applicable | 2,444 ms for zero rows |

Writer timestamps put the start of the measured renewal hold about
8 ms before the credential acquisition interval started. Cancellation
was already in the append transaction when the request expired.
Its final COMMIT outcome is unknown. The read query's wall time
includes driver and host scheduling. It does not show 2,444 ms of
execution inside SQLite, and the writer logs give no breakdown of
the original second-scale holds. The ordinary baseline comparison
below did not reproduce those holds.

### Direct renewal comparison

The first comparison ran baseline, candidate, candidate, baseline
in that order. The confirmation reversed the order. Each row below
contains 96 timed calls from the confirmation. Values are in µs.
Columns before the hold range are medians. The hold tail estimates
are descriptive and the columns are not additive across percentiles.
Activation includes pruning. Ordinary SQLite `fsync` ran once per
measured renewal in every row for that backend.

| Backend | Readers | Revision | Acquire | Clock | Lease UPDATE | Activation | Pre-COMMIT work | COMMIT | fsync | Hold p50 / p95 / p99 |
| --- | ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| SQLite | 1 | Baseline | 60.3 | 51.4 | 51.9 | 245.8 | 342.2 | 218.7 | 94.3 | 552.0 / 861.8 / 963.1 |
| SQLite | 1 | Candidate | 33.3 | 29.8 | 41.1 | 21.4 | 99.9 | 147.1 | 59.5 | 251.6 / 441.8 / 587.3 |
| SQLite | 4 | Baseline | 65.0 | 58.0 | 57.7 | 591.3 | 715.4 | 251.3 | 109.0 | 988.8 / 1,387.5 / 1,620.4 |
| SQLite | 4 | Candidate | 70.8 | 59.6 | 65.1 | 33.6 | 169.1 | 259.1 | 114.3 | 425.5 / 621.6 / 683.3 |
| PostgreSQL | 1 | Baseline | 305.8 | 300.5 | 309.3 | 690.4 | 1,298.7 | 445.6 | — | 1,789.3 / 3,106.8 / 6,901.8 |
| PostgreSQL | 1 | Candidate | 316.5 | 304.0 | 313.8 | 666.9 | 1,318.8 | 442.1 | — | 1,793.3 / 2,686.9 / 2,810.3 |
| PostgreSQL | 4 | Baseline | 383.7 | 358.7 | 411.3 | 1,041.7 | 1,830.7 | 624.2 | — | 2,469.0 / 3,235.3 / 4,724.3 |
| PostgreSQL | 4 | Candidate | 360.9 | 356.3 | 392.9 | 1,021.4 | 1,775.8 | 558.7 | — | 2,357.4 / 3,265.8 / 4,854.0 |

The two initial A/A median hold readings were 533 and 451 µs
with one SQLite reader, and 1,309 and 1,324 µs with four. The
first A/B block cut the four-reader median from 652 to 402 µs
and the activation median from 338 to 23 µs. Its candidate
p95 hold was 8.019 ms against 0.769 ms on baseline. Pre-COMMIT
work, sync and unchanged PostgreSQL paths were also more variable
in that block. The confirmation cut the same medians from 989
to 426 µs and from 591 to 34 µs. This confirms the avoided SQL
and shorter ordinary renewal work. It does not establish a lower
tail under arbitrary contention or explain the original 1.7 s
holder.

### CLI fixture intervals

Both SQLite and both PostgreSQL cases completed with the original
assertions on each revision. The table uses command markers around
the successful abandonment and Task cancellation on the candidate.
Ranges are observed minima and maxima in ms across the two fixtures
per backend. Abandonment performed two credential snapshots per case.
The snapshot rows cover credential preparation only.

| Backend and operation | Writer acquisitions sampled | Acquire | Pre-COMMIT work | COMMIT | Ordinary fsync in COMMIT |
| --- | ---: | ---: | ---: | ---: | ---: |
| SQLite, abandonment credential preparation | 4 | 0.019–0.032 | 0.102–0.147 | 0.024–0.031 | 0 |
| SQLite, cancellation append | 2 | 0.021–0.043 | 0.748–0.813 | 0.232–0.475 | 0.058–0.292 |
| PostgreSQL, abandonment credential preparation | 4 | 0.252–0.574 | 0.889–1.969 | 0.250–0.458 | — |
| PostgreSQL, cancellation append | 2 | 0.276–0.328 | 2.855–3.271 | 0.543–0.544 | — |

Zero-row cancellation SELECT maxima were 0.264 ms (40 samples)
on SQLite and 1.183 ms (43 samples) on PostgreSQL. PostgreSQL
client backends reported 126 WAL syncs totaling 49.463 ms across
both marked cases, including their setup and teardown. This is
a server-side aggregate, not the fsync time of one cancellation.
Across the unmarked baseline and candidate pairs, respectively,
they recorded 126 and 129 WAL syncs totaling 40.877 and 65.290 ms.

## Decision

Adopt the SQLite change in
`35a0c1b0cbd197e11dcabbf5f01b0dfb5f87cc97`. A routine renewal
only changes the expiry, and registration and retirement already
recompute activation in their writer transactions. When renewal
removes no expired SQLite readers, it now does three SQL statements
before COMMIT instead of four. It still prunes expired readers and
recomputes the common Event versions after a removal. PostgreSQL
retirement can remove a reader without obtaining the Ledger writer.
Renewal there still has to activate any versions made eligible by
that retirement. Both backends keep the lease timing, COMMIT and sync
configuration, and transaction boundaries.

The registry contract now checks that renewal activates an eligible
version immediately after pruning the expired reader, before any
retirement could hide a missed activation. A replay of an expired
or newly incompatible reader remains rejected. Independent review
found no change to these rules. Absolute timings depend on the
host, backend and competing load. The avoided statement is a
property of the SQLite path on an unchanged reader set.

### Originals and reproduction

The [normalized renewal samples](ledger-reader-renewal-writer-samples.tsv)
are in acquisition/work/COMMIT nanoseconds and retain the cohort, backend,
reader count and sample ordinal. Their SHA-256 is
`b74573d30638941df2151c200a673e28544fcbbbdd18f40b975a263949428e0b`.
The original incident log SHA-256 is
`73f92e35fddeb2c1855917978e83c403cc931102c67079acda15fb37dcab02af`.
The marked CLI extract SHA-256 is
`d267aefeebd11ba388b3f5be0cc99f94369446c65b4e637983f4e8ff0ab5837f`.
Raw process logs, CLI and sync probes, and the temporary instrumentation
are retained by the trial owner. The instrumented comparison patch
SHA-256 is `5b6f95b343e14b5b742e380622d33b1da57c679110d13475c8509d51d6aced06`.
Contact the maintainers with this record and the checksum for access.

To reproduce the fixture, migrate a fresh WAL SQLite Ledger or a
disposable PostgreSQL 19 database, call
`Storage::register_ledger_reader` for each reader and renew the
first reader with `LedgerReaderLease::renew`. Register the same
current Event variants in every reader. Run the two
`coordinator_assigns_and_assignee_reads_and_reports_from_verified_panes`
and `coordinator_creates_four_roles_while_work_is_active` smoke
contracts and their existing PostgreSQL counterparts for the end-to-end
rows. Use the CI PostgreSQL image and the test-only disposable marker.

## Revisit conditions

Reopen the latency diagnosis if a representative run reproduces the
second-scale renewal or cancellation holds. Preserve the existing
deadline and use per-statement, COMMIT and device timing from the
same fixture windows to distinguish scheduler delay and SQLite sync.
The historical acquisition and hold warnings are not evidence of
an index problem or a reason to change durability.

The registry contract run passed all 20 selected cases across SQLite
and PostgreSQL 19. The initial contract run found a fixture that
dropped the activation table during a renewal that now correctly
skips activation. The updated fixture expires a peer to exercise
the same activation failure and rollback classification. The
disposable PostgreSQL service was stopped and removed after the
measurement and contract run.
