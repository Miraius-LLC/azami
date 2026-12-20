+++
topic = "server"
date = "2026-12-20"
trial_kind = "latency"
title = "Measure the everyday direct delivery migration with 80,000 Events"
status = "In progress"
reason = "The explicit migration and rollback drill are pending on a disposable PostgreSQL 19 Ledger."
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
