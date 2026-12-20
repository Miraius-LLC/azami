+++
date = "2026-12-20"
topic = "storage"
trial_kind = "diagnosis"
title = "Resume writer history from committed Team Events"
status = "Adopted"
reason = "In the 40,000-Event fixture, the warm writer reads only the committed suffix on the measured commands. Member addition falls from 80,014 Event rows to one and Delivery input admission falls from 40,012 rows to one."
+++

# Incremental writer history

The incremental writer candidate is outside develop.

Target: `packages/storage/src/ledger/writer_history.rs:246` in the candidate. Timing and memory depend on the machine; the row counts describe the fixture.

## Preregistration

Use a disposable Ledger with 40,000 Events in one Team on SQLite and
PostgreSQL 19. Compare Message submission and receipt recovery, Task
creation, Result, Task close, Member add, and Delivery input admission.
Count Event rows returned to the writer, including full history, suffix,
and individual Event reads. Measure the first read separately from
subsequent operations with an existing committed prefix. Repeat each
successful observation twice on fixtures with the same starting state.
Track failures and any routes left outside the fixture.

Adopt when the warm writer reads only newly committed Events on the
covered routes, the stored Event sequences and results agree, and the
cache excludes rolled-back writes. Verify through separate Storage
connections on both engines. Record the retained entry and byte-weight
budget and its use on the long Team. This trial counts rows and does not
use elapsed time as an acceptance threshold.

## Conditions

Compare the retained-Ledger base `66306ea2` with the writer history
implementation at `52abdba1`. The trial uses an isolated database, one serialized test
caller, and a new storage connection before the first Message submission.
The before and after cohorts each use two fixtures per backend on Linux
x86-64, with PostgreSQL 19.0 and the locked Rust test profile. The RSS
and optimized clone samples also use macOS arm64.
Fill the Team to 40,000 Events with synthetic Message facts. Then submit
and reconcile a Message, create a Task, write its Result, close it, add a
Member, and admit input for the original Message Delivery. Use the same
fixture and row counters at both revisions. The fixture does not use
production credentials, bodies, or a copy of the production Ledger.

Run the two ignored `incremental_writer_trial_*` storage tests with
`--nocapture`. Supply the documented disposable PostgreSQL environment
and a new database for each PostgreSQL invocation. The SQLite fixture
creates its own file. Set `AZAMI_EXPECT_WRITER_SUFFIX=1` on the candidate
to assert the warm row budget. For the baseline, use the same trial module
and the `counted_streamed_rows` helper beside the existing Directory
counter. The trial reports streamed or batched history rows and separate
point Event reads. It excludes user-facing reads outside the writer budget,
database index I/O, statement overhead, and fixture setup.

Run the two ignored `writer_history_keeps_nine_teams_*` cases to measure
the working set. Seed one 40,000-Event Team and eight 5,000-Event Teams.
Read all nine prefixes once, then visit the Teams in order for two
rounds. In round one, each writer reads zero Event rows before its append.
In round two, it reads the one Event appended in round one. Count the
retained prefixes and their aggregate weight after both rounds. Use
`/usr/bin/time` on the already-built test executable for peak RSS.
These four long-history tests use explicit selection and dedicated databases.

## Results

| Writer entry | Baseline history rows | Candidate history rows | Point Event rows, both |
| --- | ---: | ---: | ---: |
| Submit a new Message | 0 | 0 | 3 |
| Resolve a recorded Message with an empty cache | 40,002 | 40,002 | 1 |
| Resolve the same recorded Message again | 40,002 | 0 | 1 |
| Create a Task | 40,002 | 0 | 0 |
| Record its Result | 40,005 | 3 | 0 |
| Close the Task | 40,006 | 1 | 0 |
| Add a Member | 80,014 | 1 | 0 |
| Admit Delivery input | 40,012 | 1 | 0 |

Task creation reuses the prefix left by Message reconciliation. Result
admission reads the Task and its two Delivery Events. Close and Member
addition each read the immediately preceding Event. Delivery input
admission reads the committed Bind Event. A Member add used two full
reads before this change. The other rows with large baseline counts used
one full history read each.

The cold read still loads and validates the full Team. Placement discovery
without a pinned Team and historical Command ID replay through a recorded
range still use their existing history queries. A new Message already
used individual Event lookups at the baseline. The new prefix therefore
affects the recorded Message retry, rather than creating a second Message
write path.

Both engines retained nine Teams across the 80,000-Event working-set test.
The retained weight was 152,445,572 bytes. On macOS the working-set test
peaked at 198,295,552 bytes of RSS. The separate 40,000-Event command
fixture peaked at 273,514,496 bytes, including its full-replay comparisons.
The PostgreSQL working-set test on Linux peaked at 126,784 KiB of RSS.
The first 64 MiB budget rejected the long fixture. An initial
instrumentation run omitted streamed rows, and another overflowed the
test stack while layering counters. The table uses corrected counters
and boxed instrumentation futures.

The short transaction fixture verifies one row read after rollback when
another connection advanced the Team, and zero rows after canceling a
suspended write with no intervening commit. It then compares the
incrementally restored projection with a full replay after a seating
batch committed on the other connection.

A single optimized macOS sample took 3.969 ms to clone a `Run` with
10,000 Tasks and 10,000 Deliveries. Starting from a seated two-role
Formation, apply Task issue, Delivery registration, fenced reservation,
and deferral for each pair. Measure `Run::clone` with `Instant` and
retain the result through `black_box`. Build the Formation test with
`profile.dev.package.azami-formation.opt-level=3`. The sample excludes
fixture construction, database reads, and the drop of the clone.

The writer reads for Delivery deferrals and the pending-reoffer sweep
remain outside this trial.

The PostgreSQL workspace preflight passed. The full check stopped at an
existing OpenSpec validation error for `add-team-messages`. Using the
same Nextest inventory and selection commands separately yielded 86
ignored cases and 64 selected PostgreSQL cases. The selection checker
accepted that inventory. It included the short PostgreSQL transaction
fixture and excluded all four long-history trials.

The [normalized samples](fixtures/incremental-writer-history/counts.txt)
have SHA-256
`8e2381aa600b205286107c3ff47fa898c34d2f2d748dd5b700a5f394bbea4a34`.

## Decision

Keep committed Team prefixes within a 256 MiB admission-weight budget.
When over budget, evict the smallest prefix first and evict the oldest
among equal weights. Weight charges fixed decoded
row and projection space plus the encoded Event strings. It is a retention
budget, separate from measured allocator use. The warm fixture retained
about 75 MB of weight for its Team. If a retained Team grows past the
budget, keep its last admissible prefix and resume from it. An oversized
Team encountered for the first time still uses a full read.

Use the existing Ledger writer lock and read the suffix with the existing
Team and sequence index. Publish a prefix after successful commit. After
rollback or cancellation, restore the prior committed prefix and proceed
from that sequence. Preserve the
original replay rules for seating batches by applying complete committed
suffixes, including Events from another Storage connection. No migration
or persisted cache state is required.

## Revisit conditions

Repeat the same 40,000-Event writer fixture on both backends if a
change to projection retention or commit publication changes suffix reads.
Compare row counts and rollback behavior against the recorded control.
