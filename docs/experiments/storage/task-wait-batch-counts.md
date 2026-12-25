+++
date = "2026-12-15"
topic = "storage"
trial_kind = "diagnosis"
title = "Count first-sweep SQL exchanges for batched Task wait"
status = "Adopted"
reason = "The first sweep uses 15 application SQL exchanges for all four candidate cases. The eight-Task before counts were 43 for empty pages and 48 for a Result on the last visit."
+++

# Task wait batch SQL budget

## Preregistration

Use the four cases and the SQL counting boundary from the
[batch design](../../../openspec/changes/archive/2026-12-25-batch-task-wait-reads/design.md#source-count)
and the [shared entry fixture](shared-command-entry-counts.md#preregistration).
Count application statements and transaction boundaries on local disposable
PostgreSQL 19. Treat the logged successful COMMIT as evidence of its one BEGIN,
which SQLx does not log. Exclude pool and protocol work, keep the same read
authorization, and assert the SQL budget without making elapsed-time claims.

## Execution and results

Use the registered PostgreSQL test
`worker_connection::postgres_member_cli_round_trip_budget` in
`cargo test --locked -p azami --test cli_smoke`, with `--ignored --exact
--nocapture` after the harness separator. Supply the three dedicated database
URLs named in CI and set `AZAMI_TEST_POSTGRES_DISPOSABLE=1`. To repeat the
before cohort, point `AZAMI_WAIT_BATCH_BASELINE_BIN` at an `azami` executable
built from `fd5af6c6`. Both executables use the same server and fixture. The old
one uses the existing singleton report reader and the candidate uses the
metadata batch. The first read after an empty sweep stalls in the disposable
pane fixture and is interrupted before any more SQL is sent. Result cases let
the command exit normally.

One observation per case on macOS with PostgreSQL 19.0 over loopback:

| First sweep | Before | After |
| --- | ---: | ---: |
| One Task, empty | 15 | 15 |
| One Task, Result | 20 | 15 |
| Eight Tasks, all empty | 43 | 15 |
| Eight Tasks, Result on the last visit | 48 | 15 |

The continuation fixture uses 19 exchanges for two metadata pages on one
reader. These counts include negotiation and reader setup. They establish
SQL call counts, not elapsed time, wire round trips, or the cost of replaying
a large Team history. The server still reloads history once per batch.

The first fixture attempt let a stalled pane request time out before the
overall wait deadline. That caused a retry and invalidated its empty-sweep
counts. Interrupting at the next local observation avoids that ambiguity.
The isolated server used for the rerun was stopped after verification.

The [eight count lines](fixtures/task-wait-batch/postgres-first-sweep.txt)
are preserved with the source.

SHA-256 of the count lines: `4b252244b92b5c9c6810abf662f1bcd261709d1af9c69e03d9a46e570701f313`.
