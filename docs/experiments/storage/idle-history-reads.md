+++
date = "2026-12-16"
topic = "storage"
trial_kind = "cpu"
title = "Attribute idle PostgreSQL reads and CPU by Server loop"
status = "In progress"
reason = "Identify whether historic Delivery registrations cause repeated Team replay."
+++

# Idle PostgreSQL history reads by Server loop

## Preregistration

Use disposable PostgreSQL 19 and release builds of `df164d9f` and
`f83582b4` (before batch 25). Seed one 11,700-Event Team with synthetic
Progress and known terminal Delivery/cancellation registrations indexed
to three enrolled Workers. Leave a separate open Task without reports
for the held reader. Verify full replay, stable observed Worker bindings
and no dispatched Delivery during the idle window.

Measure Server-only, three connected Workers, and those Workers plus one
held `task wait`. Compare the Workers cohort with no historical
registrations and with double the Event history while keeping the
historical registration counts fixed. Compare the same active Workers
cohort before batch 25. Observe for 36 seconds after setup and readiness.
After each applicable idle sample, time serial Team status and Task list
against the same fixture. Foreground commands run outside the idle
count window.

Attribute SQLx statements and returned rows to entry spans. Compute
PostgreSQL DataRow bytes for the full Event projection from its typed
columns. Capture aggregate DB-to-Server TCP payload and DataRow counts
through an isolated loopback relay. Count per-loop CPU from thread CPU
across async polls, excluding time asleep or awaiting a database reply.
Compare with process CPU over the same interval. The relay, allocator
and fixture can contribute residual overhead. Keep those boundaries
distinct and preserve sparse periodic observations and failed attempts.

Compare the measured order of magnitude with the supplied deployment
counters. Do not inspect or change the live Server. All retained raw
outputs use synthetic or numeric records. Keep originals, hashes and
decisions together.

## Conditions

Pending.

## Results

Pending.

## Decision

In progress.

## Revisit conditions

Use the same fixtures to compare a bounded replay reduction and verify
eligibility of late or previously unresolved Deliveries.
