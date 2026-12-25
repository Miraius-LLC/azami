+++
date = "2026-12-25"
topic = "storage"
trial_kind = "diagnosis"
title = "Bound held Team closure notice checks by delivery ID"
status = "Adopted"
reason = "The existing delivery-ID indexes bounded notice lookups by the current Worker offer list on both backends and preserved the ordered eligible deliveries."
+++

# Held Team closure notice checks

## Preregistration

Compare the query in `94188e1b4` with a held-delivery-first query using the
same synthetic Ledger and bound parameters. Use SQLite statement scan
statistics and PostgreSQL 19 `EXPLAIN (ANALYZE, BUFFERS, TIMING OFF)`
with a forced generic prepared plan. Take two samples of each query for
each backend and cohort. Adopt the change if the ordered results agree
and the frozen closure branch uses existing delivery-ID indexes to
avoid scanning the notice table. Use lookup counts for the decision.

## Conditions and results

The analyzed Ledger contains 100,003 notice rows and 100,005 held
delivery rows. The fixture includes three known current-generation
closure offer IDs, one of which was already admitted through the
legacy route. The expired cohort keeps 100,000 historical notices
past their deadline. The recent cohort makes those same notices
current and assigns them to a different Node. Both cohorts also
have one active-seat Message and one Message for a retired seat.
The query takes the same clock, Node and reason in every sample,
and the candidate also receives the three offer IDs.

| Backend and cohort | Notice work in `94188e1b4` | Notice work by delivery ID |
| --- | --- | --- |
| SQLite 3.54.0, expired history | 3 command-ID probes | 3 delivery-ID probes |
| SQLite 3.54.0, recent notices on another Node | About 100,000 command-ID probes | 3 delivery-ID probes |
| PostgreSQL 19.0 generic, expired history | Parallel sequential scan of all 100,003 notices | 3 delivery-ID probes |
| PostgreSQL 19.0 generic, recent notices on another Node | Parallel sequential scan of all 100,003 notices | 3 delivery-ID probes |

The counts were consistent across both samples. Both queries returned the
same three ordered rows in every sample. Two were eligible closure notices
and one was the active-seat Message. The admitted notice and Message for
the retired seat stayed out. The held branch used the direct delivery
primary key three times before reading notices. All data was synthetic.
These measurements describe this fixture and its execution plans.

An initial SQLite CLI lacked scan statistics. The rerun used SQLite
3.54.0 with statement scan statistics enabled. The first PostgreSQL
candidate plan omitted explicit prepared parameter types and stopped
before execution. The measured plan declared the same text and bigint
types supplied by the application's bindings. The preserved SQL,
fixtures, plans and setup diagnostics have a checksum manifest with
SHA-256 `72160794bdae8d33280ab35babb7bfb3881711e7458a7ad8a727a7e5eedd0d94`.

## Decision

Use the current Worker's closure offer IDs to look up waiting
deliveries with definitive pre-input evidence. Read the corresponding
notice by delivery ID, then check its existing deadline and eligibility
conditions. The ordinary active-seat branch still supplies the
candidate set for dispatch after a held head expires. The schema and
indexes require no changes.

Revisit the plan if the number of concurrent held closure offers
per Worker grows enough for the generic plan to stop using the
delivery-ID indexes.
