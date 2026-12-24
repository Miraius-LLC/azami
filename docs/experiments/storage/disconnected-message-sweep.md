+++
date = "2026-12-24"
topic = "storage"
trial_kind = "wall"
title = "Skip the Ledger writer for an empty disconnected Message sweep"
status = "Adopted"
reason = "The empty probe skips the writer. It visits zero waiting rows for a protected seat and at most one pass for an offline seat on both databases."
+++

# Skip the Ledger writer for an empty disconnected Message sweep

## Preregistration

Compare the baseline sweep and candidate read probe on 10,000 waiting
Messages with no eligible settlement. Use the existing schema and indexes.
Include a disconnected recipient with only unoffered rows and a connected
recipient protected by its lease. Confirm zero matches and count visited
delivery rows. Record warmed statement wall time. Use two warm-ups, five
baseline pairs to check variability, and five alternating baseline/candidate
pairs per cohort and database. Adopt if the empty path takes no Ledger writer,
visits at most one pass of the waiting rows, and avoids unrelated Ledger
history. Timing is descriptive and does not set a release threshold.

## Conditions

Baseline `934944519f83379ee4dafc9a6414d45daf2597da`. The candidate shares
the eligibility predicate between its read probe and its write
([predicate and entry point](../../../packages/storage/src/ledger/messages/direct.rs#L1999),
blob `869ed20638c5263cac1433004e688991d6802bff`).

The synthetic fixture loaded the complete baseline migration on SQLite
3.54.0 and PostgreSQL 19.0, then inserted one recipient seat, 10,000 Message
Events and envelopes, and one unoffered `waiting` delivery per Message.
The envelopes expire at 200 and both statements use time 100. The same seat
is tested with an empty protected list and with its Worker in the list.
Run `ANALYZE` after insertion and keep all indexes from the migration.

Use the baseline `WITH due … UPDATE … RETURNING` from
`notice_disconnected_messages` with limit 128, and the candidate
`SELECT EXISTS` from the same entry point. Run baseline statements inside a
writer transaction and candidate statements inside a read transaction. Count
rows from `.scanstats on` for SQLite and actual rows plus rows removed by
filter in `EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON)` for PostgreSQL. Measure
SQLite with `.timer on` and PostgreSQL with its reported execution time.
Times exclude transaction setup, lock acquisition, and commit.

SQLite ran on an arm64 macOS host (Apple M5 Pro, load averages
1.50/1.71/2.74). PostgreSQL ran on a 32-logical-CPU Linux host
(AMD Ryzen 9 9955HX, 1.37/1.56/1.93). The disposable databases had one
measurement session each. Other host activity was not controlled.

## Results

All four groups completed two warm-ups, five A/A pairs, and five
alternating A/B pairs. Each executed sweep returned no candidates and
updated zero rows. Times are median (range), in milliseconds.

| Engine and seat | Delivery rows, baseline → probe | Baseline | Probe | Largest A/A difference |
| --- | ---: | ---: | ---: | ---: |
| SQLite, offline | 10,000 → 10,000 | 0.448 (0.437–0.476) | 0.707 (0.668–0.744) | 0.043 |
| SQLite, protected | 0 → 0 | 0.046 (0.045–0.048) | 0.025 (0.023–0.031) | 0.015 |
| PostgreSQL, offline | 10,000 → 10,000 | 0.582 (0.557–0.622) | 0.644 (0.604–0.705) | 0.243 |
| PostgreSQL, protected | 0 → 0 | 0.040 (0.036–0.044) | 0.027 (0.025–0.027) | 0.013 |

The [sample journal](fixtures/disconnected-message-sweep/samples.tsv) has
SHA-256 `022f2779c9ac84d348c15a1c15e2487e0dde3b1afd6be40eb9875d6d6729b555`.
Raw plans are available from the maintainers by checksum.

| Raw plan | SHA-256 |
| --- | --- |
| SQLite, offline | `a411a2574611251b431e7261263fc96109318c8180117225299e3ac8b90ccb7f` |
| SQLite, protected | `b7386c2c1978830794b77cc3bf5e666589d6c7a6c0fe6f3917ce7db477eacd98` |
| PostgreSQL, offline | `f5ca27d94f5fbf5fdddec9add81230ad24d55b665b5a7cc72f2c0ebf4dba3e66` |
| PostgreSQL, protected | `0f4ca34e0c1381923e91d39561bdb551432a5db5757254cc6a4f4587c27710f9` |

## Decision

Adopt the read probe with the existing indexes. An offline recipient's
waiting rows still require one pass, and in this fixture the SQLite probe
took longer than the baseline statement. Neither engine read Message
envelopes or Ledger Events for these empty cohorts. The empty probe holds no
writer lock, also verified by the storage contract while a writer is held.
The lock behavior is independent of machine speed. Timings depend on the
machine and planner, and exclude end-to-end contention.

## Revisit conditions

Repeat the same probe with the production distribution of waiting rows
and competing writers if an empty pass approaches the maintenance budget.
