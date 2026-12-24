+++
[[trials]]
date = "2026-12-24"
topic = "cli"
trial_kind = "latency"
title = "Read Message placement Events with the seat lookup"
status = "On hold"
reason = "The candidate removes four PostgreSQL exchanges per write and passes the macOS workspace check. Windows verification is pending."
anchor = "results"
revisit_when = "Run the Windows workspace check on the boxed implementation before integration. Compare wall time again only if it shows a consistent paired change."
+++

# Message write placement Event lookups

> Historical fixture source at `0f062f052`: [`docs/experiments/cli/fixtures/message-placement`](https://github.com/Miraius-LLC/azami/tree/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/cli/fixtures/message-placement).

<a id="preregistration"></a>

## Preregistration

The PostgreSQL command census found the same point-query shape four
times per seated peer Message write. It fetched the distinct sender and
recipient placement Events once per Prepare and once per Execute. Test
joining the existing seat lookup to the indexed placement Event without
reusing sender or recipient authority across transactions. Preserve
authorization, inquiry and delivery semantics, including placement
changes and rebind lineage.

Use debug binaries on the same isolated Linux host and PostgreSQL 19
installation. Match the seated coordinator sending to a second Member
by ID, the JSON option, fixed body and fixture as in the
[command census](../postgres-command-round-trips.md#results).
Use two cohorts of ten successful measured calls per revision in
A1/B1/B2/A2 order, with one warm-up and a disposable database for each
cohort. Count SQL statements, explicit transactions, PostgreSQL
Query/Sync-to-ReadyForQuery exchanges and elapsed CLI process time,
with checks of the JSON fields. Normalize only fresh command IDs
(including their Message ID and lookup command copies) and the
acceptance time. Do not interpret small differences inside the A/A
spread as latency improvements. Adopt only where the point queries
and exchanges fall and the JSON and targeted behavior checks agree.

## Conditions

Compare baseline `ca6857bc82b5694b5da1bcffb58159bb88b008b0` with
storage candidate `b51c6223a`. The initial candidate `ae931b64b`
kept the joined Event row inline. Its workspace check hit a stack
overflow and the final candidate boxes that row.

The fixture ran on shared Linux x86_64 with 32 logical CPUs, Linux
7.3.6, Rust 1.100.1, Bun 1.5.0, debug binaries, and a separate
PostgreSQL 19.0 cluster per cohort. Servers start before the warm-up.
Count only SQL attributed to the RPC, using the
[PostgreSQL census](../postgres-command-round-trips.md#results).
CLI process time starts before launch and ends at exit and stdout
collection. It excludes the PostgreSQL log markers and JSON parsing.

The final comparison occupied the only running shared-queue slot at
entry and exit. One-minute load at the first and last cohort starts was
0.72 and 0.82. The initial candidate also completed an
[independent comparison](../fixtures/message-placement/unboxed-summary.tsv)
and a [comparison alongside the PostgreSQL target check](../fixtures/message-placement/colocated-summary.tsv).
These use the unboxed revision only. Each comparison ran 40 measured
calls and four warm-ups with successful exits.

The baseline CLI and Server fixture SHA-256 values were
`7203ef88e3d8001e1e043f3fa70fd42377d324af896f3ff93ebdd80a7bf7e9a0`
and `5245ccbc62d85167fb855e7ec9b62759ddeac47675c331c7945d5fd26460360e`.
The final candidate values were
`99e5b7f884c097dd6e737136208c2028a4182784f4468846929ed67025cd39e2`
and `c120c6362d1ce3e1472fdfa3ea6d49a91af73751e97ce8aaa432c3da867d44b2`.
Find the [fixture and publishable artifacts](../fixtures/message-placement/README.md)
with their checksums. Raw PostgreSQL, wire and fixture journals include
local addresses and paths. Authorized readers can obtain them from
the maintainers using the [original hashes](../fixtures/message-placement/ORIGINAL-SHA256SUMS).

<a id="results"></a>

## Results

| Revision | Calls | SQL statements | Explicit transactions | PostgreSQL exchanges | Server connections / RPCs | Min / p50 / p95 / max (ms) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Baseline | 20 | 45 | 3 | 49 | 1 / 2 | 34.525 / 39.593 / 47.193 / 57.548 |
| Candidate | 20 | 41 | 3 | 45 | 1 / 2 | 31.245 / 35.928 / 41.923 / 44.608 |

The [cohort results](../fixtures/message-placement/summary.tsv) show
a baseline A/A p50 spread of 3.380 ms. Per-pair changes in p50 were
+2.445 ms and −7.932 ms in measurement order. The candidates preserved
the four-exchange reduction across trials. The elapsed-time effect is
inconclusive.

The [placement-query counts](../fixtures/message-placement/placement-selects.tsv)
fell from 4 to 0 separate point SELECTs per invocation. The two current
placements come from distinct Events. The
[seat queries](../../../../packages/storage/src/ledger/enrolled_seats.rs#L450)
fetch the current seat and its indexed placement Event in the same
statement. The existing decoder and backward rebind traversal still
resolve Role authority. Prepare and
Execute each read current evidence in their own transaction. The
[normalized JSON receipt](../fixtures/message-placement/normalized-output.json)
matched in every sample and warm-up. The comparison substitutes the
generated Command ID and its Message ID and lookup-command copies, along
with the acceptance time.

### Verification

The macOS workspace check on `ae931b64b` reported 1,778 passed,
one failed and 155 skipped, exit 1. The
`member_discovery_history_and_command_exchange_budgets_are_constant`
test exhausted its stack. That test passed with the boxed placement
row, under the CI profile with default stack settings.

The boxed revision also passed the isolated PostgreSQL 19 tests for
Message storage, replay and point-read budgets, and the private
coordinator-to-coordinator CLI round trip. The targeted run reported
three passes, 794 filtered, exit zero.

The macOS workspace check on `488d2d459e814962c8d52193cbc2d938ded76117`
passed all 1,779 tests, with 155 skipped, exit zero.

### Future layout

The [layout probe](../fixtures/message-placement/README.md) extracted the
overflowing test's unchanged async body and used `std::mem::size_of_val`
on that future and its nested futures. It used debug builds of
`ae931b64b` and `b51c6223a`, Rust 1.100.1, and Linux x86_64. It
constructed those futures without polling them. The unchanged macOS test
execution above provides the stack-overflow regression check.

| Measured object | Inline (bytes) | Boxed (bytes) | Reduction (bytes) |
| --- | ---: | ---: | ---: |
| Full test body future | 56,024 | 44,984 | 11,040 |
| `discovery_exchange_contract` future | 55,968 | 44,928 | 11,040 |
| `current_seat_discovery_contract` future | 55,128 | 44,088 | 11,040 |
| `CurrentSeat` | 544 | 200 | 344 |

The full test body future shrank by 19.7%. The
[recorded byte counts](../fixtures/message-placement/future-layout.tsv)
describe type layout on the measured platform. Peak stack usage and
Windows layout were unmeasured.

## Decision

Retain the four-exchange reduction for review. Windows verification is
pending before integration. Treat elapsed time as inconclusive and use
the protocol exchange counts as the measured effect.

## Revisit conditions

Keep the same isolated PostgreSQL version and peer write case. For a
latency claim, collect enough paired cohorts to show a consistent
direction beyond baseline variation, with no concurrent build or check.
The current count ranges apply to this fixture. Other deployment and
hardware conditions have yet to be measured.
