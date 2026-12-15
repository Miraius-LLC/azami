+++
date = "2026-12-15"
topic = "storage"
trial_kind = "diagnosis"
title = "Count private Team Message storage exchanges"
status = "On hold"
reason = "The storage contract passed with 10 exchanges to prepare and 21 to submit across Teams. The integrated command path and writer occupancy are pending."
revisit_when = "Run the integrated command on two Teams and compare storage and end-to-end counts separately with the immutable-ID fixture."
+++

# Private Team Message storage exchanges

## Preregistration

Count awaited SQL statements plus explicit transaction boundaries in the
immutable-ID storage slice. Include the PostgreSQL advisory writer lock.
Exclude migration, pool checks outside transactions, statement preparation,
rollback paths, and test setup. Classify successful transactions by their
operation-specific SQL. Use the storage contract in
`packages/storage/src/ledger/messages/tests.rs` and confirm its outcomes
before reporting counts. Do not infer timing from counts.

## Conditions

One isolated PostgreSQL 19.0 installation on loopback on the arm64 macOS
development machine. Use the test profile and the disposable, newly migrated
schema with two Teams under one Operator on two Workers and a foreign Team.
Enable PostgreSQL statement logging for the fixture with bind parameter
values disabled. Count `statement` and `execute` records between BEGIN
and COMMIT per PostgreSQL process. Group by the distinguishing statements
for preparation, submission, reads, receipt and preparation lookup, sealing,
and cleanup. Aborted transactions are excluded. Baseline `67cc2684` has
no Message write or read. Candidate `a6156fb` adds the storage entries in
`packages/storage/src/ledger/messages.rs`. CPU allocations and host load
were not sampled.

## Results

| Operation | SQL exchanges | Committed transactions |
| --- | ---: | ---: |
| Prepare within a Team | 9 | 2 |
| Prepare across Teams | 10 | 38 |
| Submit within a Team | 20 | 2 |
| Submit across Teams | 21 | 26 |
| Read exact Message or inbox page | 7 | 12 |
| Lookup recorded outcome or replay submission | 6 | 4 |
| Lookup through the preparation table | 8 | 4 |
| Seal an open preparation | 7 | 4 |
| Sweep one preparation and three bodies | 11 | 1 |

The [statement tally](fixtures/team-message-sql-counts.txt) contains
only operation counts. Its SHA-256 is
`2a5a042825879d835897b6a5326330ef954e3ca9cd7586e4295124c1087b7deb`.
No paired change, A/A timing sample, or full CLI invocation was measured.

## Decision

Keep the counts as an initial storage baseline. They describe SQL operation
shape for this fixture and do not establish latency or writer occupancy.
The SQLite and PostgreSQL correctness contracts passed independently of
counting. CLI, protocol, and native notice registration are separate.

## Revisit conditions

Use the same successful immutable-ID cases on two Teams after wiring the
real CLI and scope discovery. Compare storage and full invocation counts
separately, and explain any storage count change that adds dependency stages.
Register a separate timing trial before making a latency or lock-occupancy
claim. The test fixture's application counts have no hardware timing input.
