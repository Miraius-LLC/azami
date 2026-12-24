+++
[[trials]]
date = "2026-12-24"
topic = "cli"
trial_kind = "latency"
title = "Read sent Message placement Events with the current seats"
status = "Adopted"
reason = "Sent-list preparation eliminated one placement SELECT per invocation while preserving results."
anchor = "results"
+++

# PostgreSQL exchanges on Formation reads

> Historical fixture source at `0f062f052`: [`docs/experiments/cli/fixtures/read-path-snapshots`](https://github.com/Miraius-LLC/azami/tree/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/cli/fixtures/read-path-snapshots), [`docs/experiments/cli/fixtures/postgres-command-round-trips`](https://github.com/Miraius-LLC/azami/tree/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/cli/fixtures/postgres-command-round-trips).

## Preregistration

Audit repeated SELECT shapes in the
[December 24 command census](postgres-command-round-trips.md#results).
Identify repeated reads within one transaction by matching the PostgreSQL
backend, command marker and transaction boundaries. Treat reads across
authorization snapshots as separate checks.

Compare `ca06ea977cc4742a78a4ca3a456f6891f281d5af` with the same revision
using the [joined placement query](../../../packages/storage/src/ledger/messages/sent.rs)
for sent Message preparation. Use an isolated PostgreSQL 19 Ledger, a
fixture Worker, a seated coordinator and reviewer, one Task with a
recorded Result, and one sent Message. Exercise the current command
syntax with a fresh CLI process per sample. Compare normalized JSON,
preserving fields that carry authority, recipient, Task and delivery
status. Treat generated fixture IDs, timestamps and opaque positions
derived from them as data that can vary between disposable Ledgers.

Use four serial cohorts in A1, B1, B2, A2 order. Warm each cohort once
and measure ten calls per command after the warm-up, for 20 measured
calls per arm. Count PostgreSQL statements, explicit transactions, and
completed PostgreSQL protocol exchanges with the existing
[attributed census](fixtures/postgres-command-round-trips/README.md).
Elapsed time covers CLI invocation through process exit and excludes
the SQL markers. Compare elapsed p50 and p95 in milliseconds as
secondary evidence. Retain the product change only if the index-backed
join removes an exchange, preserves the scope and output, and passes
the workspace check.

## Historical census and snapshot audit

Counts are per invocation in the earlier fixture. The SELECT shapes
come from the attributed SQL journal. A repeated shape can occur once
in several transactions.

| Command | SQL statements | PostgreSQL exchanges | Repeated shapes and boundary |
| --- | ---: | ---: | --- |
| `task wait` | 22 | 28–29 | Worker registration and Team history across Prepare, reader opening, held reads and authorized body retrieval. |
| `task read` | 18 | 23–24 | Worker registration and Team history across Prepare, proof consumption, metadata selection and current authorization for retained Report text. |
| `member show` | 15 | 20–22 | Worker registration and seat Team sequence across Prepare and proof consumption. Display names are already batched. |
| `message list` | 13 | 16–18 | Worker registration across Prepare and Execute. Seat and its placement Event were fetched separately within each transaction. |
| `message read` | 12 | 15–18 | Worker registration across Prepare and Execute. The earlier Execute read the seat and its placement Event separately. |
| `team show` | 11 | 15–16 | Worker registration and Team history across Prepare and Execute. Notice status is a separate result in the Execute snapshot. |
| `task list` | 11 | 14–15 | Worker registration and Team history across Prepare and Execute. Advisory lock acquisition orders the writer-fenced snapshots. |
| `pane list` | 9 | 12–13 | Worker registration and seat Team sequence across Prepare and Execute. Pane rows come from in-memory observations. |
| `member list` | 9 | 12 | Worker registration and Team history across Prepare and Execute. |

The starting revision already joins the placement Event for the
Message body and outbox reads. Sent-list preparation can reuse that
query inside its existing read transaction. It compares the same seat
key and the same Team and Event IDs, then runs the same Role decoder
and predecessor lookup on a rebound placement. The LEFT JOIN retains
the missing-Event path. The transaction still verifies Worker
registration and the operation still consumes and checks the proof
through the original Server entry.

Task report metadata and body readers intentionally verify current
authority at different snapshot boundaries. The reported 18–22 SQL
statements do not justify reusing authorization across those
boundaries. Member and Pane discovery also recheck the current seat
selection when consuming the preparation. The audit found no repeated
same-transaction SELECT of identical values in those census cases.

## Conditions

Baseline `ca06ea977cc4742a78a4ca3a456f6891f281d5af`; candidate
`92a4e208555b1cc49737dc6522e467b8f1ffbfac`. Same isolated Linux x86_64
host with 32 logical CPUs, PostgreSQL 19.0, Rust 1.100.1, Bun 1.5.0, and
debug binaries. One-minute load at cohort entry ranged from 4.34 to 4.79.
Another shared slot was available, so elapsed values do not establish
a latency gain. The first setup stopped before build because the copied
checkout was outside the trusted mise paths. Retain that log and use the
exact copied checkout as the trusted path for the successful run.

Use the [specialized scenario](https://github.com/Miraius-LLC/azami/blob/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/cli/fixtures/read-path-snapshots/specialize.ts)
on a copy of the census scenario before applying its existing instrumenter.
Build the CLI and fixture with the same instrumented SQLx driver. The
scenario takes the CLI under test in `AZAMI_CENSUS_CLI`. Run the census
driver on a fresh cluster for each of A1, B1, B2, A2 with ten measured
rounds. Normalize only generated IDs, observation age and time fields,
loopback ports, and cursor scope hashes. Preserve result bodies, stages,
roles, recipients, Task sequences, and the exit codes.

The baseline CLI and probe SHA-256 values were
`994461c3f12afec5973ab3d7a606079d25a6cd1e60a16e2139cec433119beb44` and
`61132e27614272ec2b604419bc5174dba6c222ef0abc29faeae1623b27eeca3e`.
The candidate values were
`b472731cb68c8151793befe7b993117315cdb3b216a649f1ecc0a9cf3360c9bb` and
`f5a6a5102069eb1b5c059517f15e40e78a1ac6b8a53827cea2153fd062fa4aaa`.

<a id="results"></a>

## Results

Twenty measured calls per command and arm, all successful. Each call made
one Server connection and two RPCs except Task wait, which made four RPCs.
The normalized JSON matched across every arm and warm-up.
Percentiles use the midpoint median and nearest-rank p95.

| Command | A SQL / transactions / exchanges | B SQL / transactions / exchanges | A p50 / p95 (ms) | B p50 / p95 (ms) |
| --- | ---: | ---: | ---: | ---: |
| `task wait` | 22–23 / 5 / 28–31 | 22 / 5 / 28 | 54.623 / 75.221 | 43.399 / 58.778 |
| `task read` | 18 / 4 / 23–24 | 18 / 4 / 23–24 | 39.197 / 65.846 | 34.653 / 51.581 |
| `member show` | 15 / 3 / 20–22 | 15 / 3 / 20–22 | 43.276 / 61.771 | 36.652 / 55.244 |
| `message list` | 12 / 2 / 15–18 | 11–12 / 2 / 14–17 | 40.348 / 56.147 | 34.046 / 52.955 |
| `message read` | 11 / 2 / 14–17 | 11 / 2 / 14–15 | 36.967 / 53.466 | 32.088 / 43.894 |
| `team show` | 11 / 2 / 15–16 | 11 / 2 / 15–16 | 38.322 / 56.314 | 33.603 / 44.922 |
| `task list` | 11 / 2 / 14–16 | 11 / 2 / 14–15 | 41.029 / 56.096 | 31.112 / 46.891 |
| `pane list` | 9 / 2 / 12 | 9 / 2 / 12 | 36.930 / 52.771 | 32.027 / 41.437 |
| `member list` | 9 / 2 / 12 | 9 / 2 / 12–13 | 36.820 / 51.838 | 30.317 / 46.978 |

The sent-list Prepare placement point SELECT occurred in all 20 baseline
calls and zero candidate calls. The candidate uses an indexed LEFT JOIN.
One candidate call opened a new connection internally, adding a
search-path initialization SELECT. Extra protocol preparation cycles
explain variation in exchanges. Other commands are controls. Their
observed variation includes history warming, connection initialization,
and prepared-statement cache state.

Sent-list baseline cohort p50 was 30.465 and 50.850 ms. Per-pair candidate
changes were +0.477 and −12.603 ms in measurement order. The changes
fall within the baseline spread of 20.385 ms. Latency and platform
dependence of the timings are unestablished.

See [per-call measurements](fixtures/read-path-snapshots/samples.tsv)
and [cohort summaries](fixtures/read-path-snapshots/summary.tsv).
The Server SQL, wire and test journals contain machine-local information.
Authorized readers can request these originals from the maintainers
using the [original checksums](fixtures/read-path-snapshots/ORIGINAL-SHA256SUMS).
Each disposable PostgreSQL cluster stopped after its cohort. The
disposable checkouts, binaries, and cluster data were removed after
preserving the original logs.

## Decision

Use the joined seat and placement Event query for sent-list preparation. Keep the other read paths as audited. The verified saving is one placement SELECT and one typical warm PostgreSQL exchange, with two explicit transactions in both arms.

## Revisit conditions

Use identical command forms and fixture state to compare collected SQL,
protocol exchanges and results. A change that combines authorized
snapshots must establish the ordering of proof consumption, current
seat verification and Report body release.
