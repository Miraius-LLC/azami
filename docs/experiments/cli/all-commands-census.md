+++
date = "2026-12-16"
topic = "cli"
trial_kind = "latency"
title = "Census of CLI command latency and ledger work"
status = "In progress"
reason = "The census and history-size comparison are preregistered."
+++

# CLI command latency and ledger work

## Preregistration

Use revision `ec282484`, a release CLI and Server built together, and
the [idle-history fixture](../storage/fixtures/idle-history/README.md)
with disposable PostgreSQL 19, three connected Worker streams, 24
registrations per Node, and synthetic pane observations. The fixture's
revision and committed source are the input specification. Record
executable and fixture digests, OS, core count, toolchain, and load at
the start and end. Use loopback HTTP and PostgreSQL TCP, a fresh
database for each cohort, and warmed services with a fresh CLI process
per sample. Run through the shared resource queue without reserving a
quiet window. Use no production service or settings.

Enumerate every compiled leaf from
[`command_definition`](../../../apps/cli/src/lib.rs#L95), including
hidden leaves. Aliases share a canonical leaf. Record each path,
exact synthetic arguments or exclusion reason, and distinguish
materially different forms such as Message status and send. Lifecycle
commands without a comparable finite CLI completion point, and paths
requiring an external host or service-manager side effect, are to be
listed with their specific reason when the fixture cannot provide them.
Use `--version` as the process-only control.

Measure one warm-up and 12 serial timed invocations per case and
history size. Interleave cases in forward and reverse order across
rounds. Use target Event counts of 5,900, 11,800, and 23,600 in
base/half/double/base order, keeping role and registration counts
fixed. Seed prerequisite state outside the timer; vary distinct IDs
for writes and record whether they affect fixture size. The two base
cohorts establish A/A variation. Keep failures with their exit and
fixed error codes. Exclude unsuccessful invocations from successful
latency statistics. Do not infer tails from these samples.

The primary result is median and maximum elapsed process time, sorted
by the first base cohort. Count successful API connections, RPC
attempts, the foreground SQL statements reported by SQLx, full Team
history reads and PostgreSQL ledger writer-lock acquisitions. Attribute
Server events by a synthetic request label so Worker maintenance and
fixture setup do not appear as foreground commands. Retain a repeatable
marker for full history reads and row counts. Mark time as history-size
sensitive only for a monotonic median change beyond base-cohort
variation; report growing history work separately when timing is
inconclusive. Stop a cohort on fixture infrastructure failure, record
partial data and identify the missing conditions. There is no product
candidate or adoption threshold in this census. Rank up to five next
measurements or optimizations by repeatable cost and shared reach.

## Conditions

Pending fixture startup and inventory validation.

## Results

Not measured.

## Decision

Measurement is pending.

## Revisit conditions

Compare a candidate only with the same successful entry point and
fixture, keeping its authorization and output behavior and measuring
the operation counts and A/A variation again.
