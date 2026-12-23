+++
date = "2026-12-16"
topic = "cli"
trial_kind = "latency"
title = "Compare explicit and targetless Task wait reads"
status = "On hold"
reason = "An immediate match used fewer reads, while idle wait decoded more rows and latency was not measured."
revisit_when = "Repeat the same fixture after sharing the initial idle snapshot with the held read and add commit-to-body latency samples."
+++

# Compare explicit and targetless Task wait reads

## Preregistration

Run the existing PostgreSQL Member CLI fixture with
`AZAMI_OPEN_WAIT_COST=1`, one command at a time, using
`worker_connection::postgres_member_cli_round_trip_budget`. Compare
explicit and omitted targets on the same candidate binary based on
`b2654e9c`. Both arms use the current coordinator, the same synthetic
Team and the same disposable loopback PostgreSQL 19 database. Use the
regular Rust test profile on the shared macOS arm64 build host.

Count the Server's command RPCs, including Prepare and Execute, SQL exchanges, and rows returned to the
ledger history decoder. The idle cohort uses a one-second deadline
before any Report exists. The populated cohort has a Result after 32
Progress Reports on one open Task. Compare two explicit invocations
(A/A), then compare one explicit with one targetless invocation (A/B)
for each cohort. There is one pair per cohort and no separate warm-up.
The count comparison is descriptive and makes no latency claim.
Ignore presentation and cursor format when comparing outcomes. Match
the exit code, Report ID and exact body. Report zero rows for queries
other than the SQL used by the ledger decoder.

Require exactly two RPCs on an immediate targetless match and no
extra Task-list or per-Task requests. Stop on a wrong or missing body,
unexpected timeout, authority change, or an unexplained count difference
in A/A. Keep failed attempts and record SQL and decoded rows even if
the candidate costs more.

## Conditions

The shared macOS arm64 host had 18 logical CPUs, Rust 1.100.1 and
disposable SCRAM PostgreSQL 19. Other work shared the host. The observed
one-minute load after the first run was 48.60. Both arms used the same
test-profile executable and the same authorized fixture. This comparison
uses counts, whose machine dependence was not measured. The first and
final fixture runs used the same workload and produced the same counts.
The final run used the candidate in this change stacked on `b2654e9c`.
The source entry points are `apps/azami/tests/cli_smoke.rs` and
`apps/server/src/workers/formation_entry.rs`.

## Results

| Cohort | Explicit A/A | Explicit A/B | Targetless A/B |
| --- | --- | --- | --- |
| Idle, deadline reached | 5 / 23 / 18 both | 5 / 23 / 18 | 5 / 25 / 24 |
| 32 Progress Reports and one Result | 4 / 24 / 117 both | 4 / 24 / 117 | 2 / 18 / 78 |

Values are command RPCs, SQL exchanges, and decoded history rows. Each of
the first and final runs attempted and completed eight invocations.
A/A spread was zero for these counts. The populated commands returned the
same body and Report ID. There were no failed or excluded samples.
Commit-to-body latency and tail percentiles were not measured.

[Raw fixture output](open-task-wait-cost.txt), SHA-256
`440631692138df3bd1bd8885461708be414f4780a94e4fa90f397aff410fc778`.

## Decision

Keep the wait behavior and the two-RPC immediate result. On the short idle
cohort, the initial snapshot and subsequent held read used two more SQL
exchanges and decoded six more rows. The populated comparison does not
establish a latency or drain improvement.

## Revisit conditions

Repeat the same fixture when an implementation can carry the initial
snapshot into the held read. Require the same outcomes, no more than 23
SQL exchanges and 18 decoded history rows for the one-second idle cohort,
and two RPCs for an immediate Report. Qualify commit-to-body latency and
graceful drain with the existing held-wait fixtures before closing the
full performance checklist.
