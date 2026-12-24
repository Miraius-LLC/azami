+++
date = "2026-12-21"
topic = "storage"
trial_kind = "latency"
title = "Measure the Team status window notice read"
status = "On hold"
reason = "Team status added one PostgreSQL statement with a p95 of 0.053–0.063 ms. CLI latency stayed inside A/A variation on both synthetic Teams."
revisit_when = "Repeat authorized Team status with retained notices and representative database latency if the query or its data distribution changes."
+++

# Team status window notice read

> Historical fixture source at `0f062f052`: [`docs/experiments/storage/team-show-window-notice-cost`](https://github.com/Miraius-LLC/azami/tree/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/storage/team-show-window-notice-cost).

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

The December 21 run used Linux x86-64 (KVM, AMD Ryzen 9 9955HX,
32 logical CPUs, affinity 8–11, glibc 2.44), Rust 1.100.1, Bun 1.5.0,
and PostgreSQL 19.0. Both binaries were unmodified release builds. The
driver, clients, Servers and PostgreSQL shared the same affinity.
Each Server used two Tokio worker threads. One-minute load at timed
cohort boundaries was 10.88–12.34. Other work on the host was
uncontrolled, and the medium Team control showed substantial
variation. Both Servers were warm at sampling, and a new client
process ran for every call.

The seed contained exactly 93,000 Events, 29 active Teams, 92,942
ordinary Messages and as many handed-off Delivery rows. The largest
Team held 45,700 Events and the medium Team 1,689. The fixture has no
window-loss notices. Its Message-heavy history and loopback connection
model routine no-notice reads at this scale. Task and Report mixes,
retained notice rows, remote database RTT, SQLite and a seated Member
invocation were outside this experiment.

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

All 320 timed observations completed with equivalent normalized
responses. Each stratum has 40 A/A and 40 A/B pairs, 20 per order.
Times below are milliseconds. Percentiles use nearest rank. The
A/A absolute pair-difference p95 is the comparison width. No timed
sample was excluded.

| Team Events | Cohort | A p50 / p95 / p99 | Other arm p50 / p95 / p99 | Median paired difference | A/A absolute difference p95 |
| ---: | --- | --- | --- | ---: | ---: |
| 45,700 | A/A | 12.103 / 16.621 / 17.143 | 12.266 / 16.537 / 17.580 | +0.410 | 2.488 |
| 45,700 | A/B | 15.102 / 23.719 / 33.472 | 16.338 / 22.140 / 24.649 | +0.016 | 2.488 |
| 1,689 | A/A | 28.317 / 53.721 / 70.993 | 26.489 / 58.892 / 85.967 | −0.847 | 29.257 |
| 1,689 | A/B | 12.301 / 15.136 / 15.771 | 12.178 / 15.075 / 15.761 | −0.176 | 29.257 |

The largest Team's A/B median pair difference was +0.016 ms in A-then-B
order and +0.006 ms in B-then-A order. The medium Team medians were
−0.062 ms and −0.900 ms, respectively. No positive quantile difference
exceeded the registered variation threshold. Tail estimates are
descriptive.

### PostgreSQL statement cost

In all 80 diagnostic calls, counting executed SQL including transaction
boundaries, the baseline ran 4 statements and the candidate ran 5. The
extra statement is [read_window_notice_status](../../../packages/storage/src/ledger/messages/direct/window_notices.rs#L347)
inside the existing repeatable-read transaction. The other statements
are BEGIN, Event history SELECT, COMMIT and Worker display names SELECT.
The durations below are PostgreSQL's logged execution time for the new
statement. They exclude parse, bind, transport and application work.

| Team Events | Notice SQL executions | p50 | p95 | p99 |
| ---: | ---: | ---: | ---: | ---: |
| 45,700 | 20 | 0.036 ms | 0.053 ms | 0.072 ms |
| 1,689 | 20 | 0.045 ms | 0.063 ms | 0.065 ms |

Both plans used the `azami_pending_window_notices_team` index for
pending notices and `azami_messages_command_id_key` to bound the
`window-task-notice:` prefix. Both index lookups yielded zero rows.
The direct-delivery sequential scan returned one row before its join
terminated, and the incident and legacy evidence lookups were never
executed. See the [largest Team plan](team-show-window-notice-cost/g11-0-notice-plan.txt)
and [medium Team plan](team-show-window-notice-cost/g11-1-notice-plan.txt).

## Decision

The trial did not resolve a CLI latency regression under the registered
comparison. On the measured empty-notice path, the candidate adds one
PostgreSQL exchange, with at most 0.063 ms at p95 for query execution.
There is no evidence here for adding an index to this path. The
integration decision and latency with actual retained notices remain open.

## Revisit conditions

Repeat matched A/A and A/B on a comparable populated Ledger if the
notice query, its indexes, or the distribution of retained Messages
changes. Use the same authorized read, one caller and the registered
latency criterion.


## Originals and cleanup

Run [the Bun driver](https://github.com/Miraius-LLC/azami/blob/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/storage/team-show-window-notice-cost/run.ts) with the
PostgreSQL 19 bin directory, the two pinned binaries and a new output
directory, inside a shared-check slot under `taskset -c 8-11`. The
driver applies [seed.sql](team-show-window-notice-cost/seed.sql) once
and clones the Ledger. The [wall samples](team-show-window-notice-cost/samples.tsv),
[SQL counts and durations](team-show-window-notice-cost/trace-counts.tsv),
[conditions](team-show-window-notice-cost/conditions.tsv),
[versions and binary digests](team-show-window-notice-cost/versions.txt)
and [checksums](team-show-window-notice-cost/SHA256SUMS) are tracked.
The tracked trace TSV spells missing query times as NA. The original
trace SHA-256 is `2b0247c0b484d23f85d8fb2685f3e4aaa54b904ad79fef33680eb254f9073078`, and the
executed Bun driver SHA-256 is `bac2155d9ed9d5415dc739386b21e6c34ae8457d5d31214cdea3dbb76c54792f`.
The [first stopped setup error](team-show-window-notice-cost/stopped-setup.json)
has no timing samples.

All fixture processes and listeners stopped. The three disposable
clusters were reclaimed after copying the numeric originals. The
builds and full fixture logs were retained for follow-up. The full
tracked-document check reported three pre-existing missing links in
the G11 design at the pinned candidate. The experiment-only document
range passed the link check.
