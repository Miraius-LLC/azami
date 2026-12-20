+++
date = "2026-12-20"
topic = "storage"
trial_kind = "wall"
title = "Replay 4 instead of 70,000 Event rows during seat discovery"
status = "Adopted"
reason = "Both backends returned 4 instead of 70,000 Events and preserved the same two seats in both generations."
+++

# Seat discovery replays 4 instead of 70,000 Event rows

## Preregistration

Compare the unscoped history query against candidate selection by Node and
pane. Each candidate goes through the same Event decoder, seating-envelope
validation and Formation replay. Use the exact same Ledger and binding
within each pair. One sample covers the awaited history query through replay
and seat collection. The primary metric is the number of Event rows returned
to storage and replayed. Elapsed wall time in microseconds is secondary.
The database may still inspect Event rows to identify seating Events.

The fixture has 70,000 Events in 88 Teams. Of those, 64 are ended Teams
with 1,090 synthetic Message-recorded Events each. Two current Teams use
the queried binding. Twenty-two active Teams and all ended Teams use a
different pane on the same Node. The fixture creates valid Team starts
and seats with the storage fixtures, appends stateless Message Events,
then ends the older Teams through the Ledger writer. There are no
production inputs. The expected result is two seats from four returned
Events after candidate selection, compared with 70,000 returned Events
before it. Both methods must agree on every seat and its order. Separate
contract tests cover historical placements, sessions, Team selections,
ended Teams, and corrupt Event envelopes.

For each backend and source generation, warm each query once. Measure
five A/A pairs of the original query, then ten alternating A/B pairs.
Stop on any result, row count, or schema mismatch. Preserve all complete
observations and log failed attempts. Time is descriptive unless the
paired change exceeds observed A/A variation. Run both backends on the
same Linux development runner with exclusive heavy-check admission,
disposable PostgreSQL 19 and a temporary SQLite file. Record host load
and toolchain conditions. No migrations or indexes are added.

Entry point: `packages/storage/src/ledger.rs:5111` (`read_discovery_seats`).
Candidate query: `packages/storage/src/ledger/enrolled_seats.rs:93`
(`visit_binding_histories`). Fixture and comparison:
`packages/storage/src/ledger/member_discovery_tests.rs:1138`.

## Conditions

Development baseline is `b749b062`. The deployment backport starts at
`793d4c83`. The tested revisions were `9a925dca` and `0dc1bf14`.
Each test binary runs both the original and candidate query paths on
the same data with the same decoder. The benchmark used the unoptimized
Rust test profile on a Linux x86-64 development runner with 32 logical
CPUs, Rust 1.100.1, PostgreSQL 19.0 and a temporary SQLite file. It occupied
both heavy-check slots. The runner's one-minute load averages were 3.48
at start and 3.26 at end. CPU frequency, caches outside the process and
work outside the shared queue were uncontrolled. The row count is a
property of the query and fixture. The elapsed values depend on the
machine, build profile and data distribution.

| Entry point | Previous unscoped history reads |
| --- | --- |
| DiscoverMemberSeats | One history query in a read snapshot. |
| PrepareFormationEntry | One placement query under the route's snapshot or writer fence. A scoped miss can add one unscoped query to distinguish an unseated caller. Message preparation takes the writer fence and reads placements once. |
| ExecuteFormationEntry | Proof revalidation can read placements once under the route's snapshot or writer fence. The command append, bound rebind, and Team-rename writers recheck placement through their admission callback. A read or retry pinned to a known Team reads that Team's history. |
| ClaimContinuationSeat | One source-placement query when planning and one when comparing a new commit plan under the writer fence. Replay of a recorded continuation uses its stored outcome. |
| ReconnectMemberSeat | One placement query under the writer fence. An explicit Team was already scoped. This RPC is absent from the deployment backport. |

Team Directory enumeration remains a separate scan over Team histories.
Message submission pinned to a Team, scoped credential issuance, and
command reconciliation by an already recorded Command ID are outside this
change.

## Results

All four cohorts completed five A/A pairs and ten A/B pairs after
warm-up. Every A/B observation returned the same two seats. Each full
read returned 70,000 Event rows and each candidate read returned four.
No observations were excluded.

All times are milliseconds from starting the history query through
completing Event replay. Ranges and medians describe the ten samples in
each A/B arm. A/A spread is the largest absolute difference within a pair.

| Generation | Backend | Full median (range) | Candidate median (range) | Median paired decrease | A/A spread |
| --- | --- | ---: | ---: | ---: | ---: |
| Development | SQLite | 1,963.48 (1,871.43–2,189.34) | 20.54 (19.74–30.43) | 1,939.77 | 125.05 |
| Development | PostgreSQL | 595.70 (513.30–646.01) | 15.38 (11.01–21.68) | 578.04 | 40.42 |
| Deployment backport | PostgreSQL | 548.90 (519.65–744.19) | 12.26 (10.01–15.84) | 537.75 | 165.26 |
| Deployment backport | SQLite | 2,099.63 (2,005.26–2,260.46) | 22.68 (19.49–27.13) | 2,074.48 | 571.00 |

The complete sample journal is
[discovery-candidate-histories.tsv](discovery-candidate-histories.tsv),
SHA-256 `27e03f3dd8c4801a875937181c282dd5c596c1828c5086df7a0168b8bc1802cd`.
The runner transcript, environment, executable fingerprints and
PostgreSQL cleanup record are retained with the project maintainers.
The fixture and the TSV are publishable. No production ledger or logs
were used in the benchmark.

The storage unit and Ledger suites passed with 99 tests on development
and 93 on the deployment backport. Each generation passed two additional
PostgreSQL discovery and occupancy contract tests and two shared
Formation CLI scenarios covering ambiguous seats and Task wait
continuation. Storage Clippy passed with warnings denied on both
generations. The timed test entry points and the contract tests use
temporary Ledgers.

## Decision

Use Node and pane candidate selection for unscoped seat lookups. In all
four comparisons it reduced the Event rows sent to storage and the
median paired time decrease exceeded the observed A/A spread. These
measurements do not estimate end-to-end RPC latency or count the rows
that a database examines internally.

The decoder and replay still report corruption in candidate histories.
Explicit Team reads still validate their scope even when the pane has
no seat. Unscoped placement queries no longer incidentally validate
ordinary Events in unrelated Teams. The full directory replay and
explicit history reads retain that validation. Neither the Team
Directory's full replay nor the read of an individual candidate Team's
large history is addressed by candidate selection.

## Follow-up verification

The unscoped calls under the writer fence use the same Node and pane
candidate query as read-only discovery. This includes Message preparation,
scope revalidation during admitted writes, continuation commit and
same-pane reconnect. Calls with an explicit Team ID or active Team name
still open the requested Team scope and validate its history. The separate
batch occupancy check already selects its target panes.

The generated fixture contains 28 histories on four Nodes that share a
pane name. It includes an initial seat, a Role move, same-pane reconnect,
cross-pane rebind, a Worker continuation using the later rebind envelope,
transfer with an open Task, and Team end on each Node. It compares the old
full replay with the candidate query for former bindings, destination
bindings and an absent Node, with and without ended Teams. It checks
placement Event IDs and ended state as well as the seats, then compares
the placements returned from both the read snapshot and writer fence.
The Role move keeps the original binding. Worker credentials for the
generated fixture use the enrollment setup available in each version,
including legacy pairing on the deployment backport.

The corruption contract covers a malformed placement and a malformed
start Event within a Team known to match. Both failures still reject
the lookup. A malformed ordinary Event in an unrelated Team no longer
rejects another Team's seat lookup. When malformed seating facts leave
the Node or pane unknown, the query includes the history for replay
because it cannot rule out a match.

The follow-up passed on development `f365fb1e` and deployment
backport `42b96821`. Storage Clippy passed with warnings denied. The
SQLite suites passed 73 and 67 tests respectively, and each PostgreSQL
binary passed the generated-history and discovery-integrity contracts.

### Existing index use

The query was explained against a separate 70,000-row planner fixture
with 70 Teams, 64 ended histories and two matching panes. These are
plans for the shipped schema, with statistics collected after seeding.

| Backend | Find candidate Teams | Fetch candidate histories | Check for an ended Team |
| --- | --- | --- | --- |
| SQLite 3.55.0 | `SCAN azami_ledger_events` | `SEARCH candidate USING INDEX azami_ledger_events_run_sequence (run_id=?)` | Correlated index search on the same index |
| PostgreSQL 19.0 | Sequential scan of `azami_ledger_events` | Bitmap index scan or index scan on `azami_ledger_events_run_sequence` | Sequential scan in a hashed subplan when enabled |

The PostgreSQL prepared query used the history index for both custom
and generic plans. Neither backend had a matching index for the Node
and pane expressions used to find candidates. The synthetic timing trial
measures the gain from returning and replaying fewer Event rows while
using the existing schema.

The retained SQLite and PostgreSQL plan transcript SHA-256 values are
`dc8a1ab19b07235f24ac01db74dc2a0c9a9feba3fb5dae0adcb45b4b1177ceaf`
and `7218b15ac5f903da9d0cf92b32dc6c49e5da49035a9452d32d284c67b82e9449`.

## Revisit conditions

Repeat the same comparisons if the seating Event codec changes, if the
production workload has many histories on the same Node and pane, or
if database scan time remains significant after reducing the work
returned to the application.
