+++
topic = "server"
date = "2026-12-20"
trial_kind = "latency"
title = "Measure the everyday direct delivery migration with 80,000 Events"
status = "Adopted"
reason = "PostgreSQL 19 preserved the 0015 history and backfilled all 1,000 current seats in each 80,000-Event sample."
revisit_when = "Repeat the three PostgreSQL 19 samples with the same 80,000-Event fixture after changing the seat projection or its migration."
+++

# Measure the everyday direct delivery migration with 80,000 Events

## Preregistration

Measure the explicit PostgreSQL 0015 to 0016 migration with
`postgres_direct_delivery_upgrades_0015_without_rewriting_events` in
`packages/storage/src/postgres.rs`. Use PostgreSQL 19 on one Linux
development runner inside the shared-check queue. Run three sequential
samples in fresh schemas. Time the complete migration call including
lock acquisition and commit, outside fixture construction and result
inspection. Collect the fixture revision, runner, SQL version, load,
individual elapsed times, and maximum.

Each sample has exactly 80,000 synthetic Events. Insert 1,000 initial
seats, 1,000 rebinds, and 78,000 unrelated Events. Verify the active
projection and the exact Event count after migration. The small fixture
also covers vacancy, Team closure, the old startup refusal after
migration, and preservation of the original migration prefix.
Report separately which operations wait on the
existing writer lock and which are stopped by the replacement
procedure. Treat the time as a duration for this fixture and machine.

## Results

Revision `801aa6af` used PostgreSQL 19.0 on a Linux 7.3.6 x86-64
development VM with an AMD Ryzen 9 9955HX and CPU range 0–31. PostgreSQL
data and the Unix socket were in tmpfs. Rust was 1.100.1. The three
calls ran sequentially in one shared-check slot. The one-minute load
before the trial was 6.41. Other host activity was uncontrolled.

| Trial | Events | Explicit migration |
| ---: | ---: | ---: |
| 1 | 80,000 | 80.73 ms |
| 2 | 80,000 | 112.44 ms |
| 3 | 80,000 | 85.08 ms |

Median 85.08 ms, range 80.73–112.44 ms. Each sample retained the 0015
migration checksums, the Event count, and the Event payload digest,
and projected the expected 1,000 Node, pane, session, and placement
Event identities. The smaller upgrade test checked vacancy and Team
closure. The new Server required explicit migration, and startup using
the previous migration list rejected the resulting 0016 Ledger.

The migration holds the PostgreSQL Ledger writer lock through commit
(`packages/storage/src/postgres.rs:371`). Commands that acquire that
lock, including Task, Message, and Report writes and Worker outcomes,
wait until the transaction ends. Reads using a read transaction do
not acquire that advisory lock. The replacement procedure stops the
Server, so the API and subscriptions are unavailable until the new
Server becomes ready. The table measures the migration call. Service
restart, downtime on production storage, and backup restoration
were outside the trial.

The previous Server checks that applied migrations form a prefix of
the build's known history (`packages/storage/src/compatibility.rs:397`).
Returning to it requires restoring a pre-0016 backup with its old
Server configuration. Restoring that backup excludes later writes.

In an isolated SQLite replacement, the actual Worker at `51740d1b`
kept its process through the Server stop, explicit migration, and
start of the candidate. It reconnected and delivered the complete
Message body to the fixture's Claude socket before and after the
replacement. This is an executable and wire compatibility check on
SQLite, separate from the PostgreSQL migration trial.

The [raw samples](everyday-direct-migration.tsv) have SHA-256
`3beb5c3e63d9ebac379f2911af2bab7dfbb97eef5830e57e4f235c5684ef4f5f`.
The restricted runner log has SHA-256
`ceb5b1981a16f9420960d5e763d3bccc39c707cd6a07d04dae8f369399262eff`.
The restricted old-Worker log has SHA-256
`6daecaec3ed6f33aec06629ed768f8b6a862bbfec21637ce9111c80a690880e4`.
Maintainers can provide access by checksum. Earlier attempts stopped
before measurements while setting up the Server fixture and the
Storage test's schema names. The first old-Worker check delivered
both bodies and failed while stopping its synthetic Claude peer.
Its log and the stopped Server run are retained alongside the
successful logs.

Both disposable PostgreSQL instances were stopped. The two PostgreSQL
data directories, build target, and verification checkout were removed
after retaining the logs and sample checksums.
