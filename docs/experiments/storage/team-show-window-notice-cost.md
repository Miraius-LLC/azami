+++
date = "2026-12-21"
topic = "storage"
trial_kind = "latency"
title = "Measure the Team status window notice read"
status = "In progress"
reason = "The release comparison and a separate count of the window notice statement are registered."
revisit_when = "Complete the alternating release comparison and compare Team status latency with the same-revision control."
+++

# Team status window notice read

## Preregistration

Compare deployed baseline `d6257deb8873027823aab0429b4de2a7e4e8c2d5`
(A) with the G11 candidate `e530d9a194646bb0acdf6bf03315936323f26f76`
(B). Use unmodified, locked Cargo release builds. The primary metric is
warm elapsed time from launching `azami --json team show --operator
--team=<id>` to successful exit with the full response captured. Count
executed SQL exchanges in a separate PostgreSQL logging run. Compare
normalized responses after removing the added empty notice field.
Use the [prior Team status latency trial](live-read-latency.md) for the
distinction between CLI wall time, a SQL exchange, and query duration.

Use one Linux development runner in its shared check slot, one caller
at a time, loopback HTTP with a disposable Operator credential, and a
dedicated loopback PostgreSQL 19 cluster. No shared deployed database or
Server participates. Warm both Servers and each selected Team before
sampling. Use one deterministic fixture with 93,000 Events, 29 Teams
and a largest Team of 45,700 Events. Keep both arms' rows identical
apart from candidate-only schema objects. Exclude wall timings taken
with SQL logging enabled. Record machine and build conditions, digests,
load at the sample boundaries, failed attempts, and sample sizes.

Measure two strata independently: the largest Team and a 1,689-Event
Team. Within each stratum take 40 A/A pairs, then 40 A/B pairs with
alternating order. Give each arm five untimed calls before each cohort.
Report arm p50, p95, p99, median signed pair difference and p95 absolute
A/A difference. Tail values are descriptive. Treat an increase as
resolved only if a quantile increase exceeds both 1 ms and the p95
absolute A/A difference. Stop on a changed fixture, unexpected
response or exit, or dropped sample. Retain partial cohorts and report
any competing work rather than removing slow calls.

Separately capture actual SQL in both arms with 20 warmed CLI calls per
stratum. Record the per-call statement counts and PostgreSQL execution
time of the notice query. Capture the plan
for the candidate notice statement on the same populated input if the
increase clears the variation threshold or the diagnostic shows
substantial row work. Attribute whole-command differences to the full
revision pair. Use PostgreSQL statement evidence to identify the
increment attributable to the notice read.

## Conditions

Pending measurement.

### Stopped setup

The first remote checkout could not resolve a tag through too many Git
alternate object stores. A standalone Git bundle of both revisions
resolved the checkout before any build or timing samples.

The first fixture-only run reached Server readiness with all 93,000
Events present. Its first Team read returned `ledger_history_unreadable`
(exit 14) before any samples were collected. The Team start and initial
seat were missing the shared Command ID required by
`validate_seating_envelopes`. The fixture now writes that shared ID and
its Command range. The corrected setup read the largest Team successfully with both pinned
release binaries. Its comparison stopped before timing because the
help commands included each disposable Server's assigned port. Before
collecting samples, the fixture was updated to normalize that exact
loopback origin in `next_commands` to a common marker. All other
response fields are still compared. A subsequent shared-slot attempt
ended with exit 143 before launching the fixture. The next shared
slot started the timed run with no earlier wall samples.

## Results

Pending measurement.

## Decision

Pending measurement.

## Revisit conditions

Repeat matched A/A and A/B on a comparable populated Ledger if the
notice query, its indexes, or the distribution of retained Messages
changes. Use the same authorized read, one caller and the registered
latency criterion.
