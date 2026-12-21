+++
date = "2026-12-21"
topic = "storage"
trial_kind = "diagnosis"
title = "Diagnose the direct delivery waiting query on reconnect"
status = "Adopted"
reason = "Adopted the Team-start CASE guard after it removed the per-Message scans and preserved ordered results on the isolated PostgreSQL 19 fixture."
+++

# Waiting direct delivery SQL on reconnect

## Preregistration

Recreate the same PostgreSQL 19 fixture that produced the interrupted
11.944-second SQLx operation. Use the same release Server seed, 93,256
Events, one synthetic Node, and the unscoped pane and window parameters.
Extract the exact PostgreSQL SQL from the existing log and match its
parameter order against `waiting_direct_messages_for_window`. Measure
the statement with `EXPLAIN (ANALYZE, BUFFERS, TIMING OFF, SETTINGS,
VERBOSE, FORMAT JSON)`. Capture table statistics before each plan set.
Compare custom and generic plans on the freshly seeded database and
after explicit ANALYZE. Include a second fresh seed with autovacuum
disabled to make the missing-statistics case observable if the regular
cluster analyzes early. Compare a pane-scoped lookup after ANALYZE.

Separate the observed operator elapsed time, database execution time
and client fetch and cancellation time. Propose a minimal SQL or index
change only after identifying the slow plan node. Preserve returned
rows and order in any diagnostic rewrite. All data is isolated copy
created from synthetic fixture sources.

## Results

All timings below come from isolated PostgreSQL 19. SQLite and everyday
deployments were not measured.

The logged statement is the unscoped Node query from
[waiting_direct_messages_for_window](../../../packages/storage/src/ledger/messages/direct.rs).
Dispatch in the Server holds the Node's dispatch mutex while
waiting for it. A reconnect can therefore hold up dispatch for that
Node until the query finishes. The interrupted operation logged
11.944 seconds and zero rows after the fixture began shutting down.
Completed queries with the same parameters returned 720 rows.
The interrupted process captured no PostgreSQL plan. The results
below establish a reproducible mechanism on its dataset.

| State | PG19 execution time | First-Event lookup for ordinary Messages |
| --- | ---: | --- |
| Fresh seed, before ANALYZE | 3.4–4.8 ms | 720 zero-match probes on the existing Team/sequence index, zero buffer hits in the lookup |
| After ANALYZE, same statement | 6.10–9.26 s | 720 scans of the sequence primary key, filtering all 93,256 Events each time |
| After ANALYZE, interleaved on the guard fixture | 6.06–6.27 s | Same 720 scans |
| After ANALYZE, guard, same fixture | 3.8–4.5 ms | Zero first-Event scans |
| After ANALYZE, existing statement, one pane | 88.0–88.2 ms | Six full primary-key scans for six Messages |

The plan changes after collecting statistics in both the default
cluster and the cluster with autovacuum disabled. Both custom and
generic plans show the slow branch. The fixture retains 93,256
Events, 110 seats in nine active Teams, 7,600 Message rows and
1,520 waiting deliveries across all Teams. The Node query returns
720, since ended Teams have no active seat. One exploratory run
stopped before EXPLAIN when the census incorrectly expected
pre-closure seat count. The recorded plans use the unchanged
fixture with the correct post-closure count.

The expensive expression is a SELECT-list subquery for
`team_start`. For an ordinary Message, `d.event_sequence` and
the joined `e.run_id` are NULL, so the expression's equality
can match no Event. The fresh plan uses
`azami_ledger_events_run_sequence` with the Team key as an index
condition. The analyzed plan estimates 3,216 matching rows per
primary-key scan and chooses the sequence-ordered path under
`LIMIT 1`; the Team equality becomes a filter. With NULL as
the search key the expected early stop never occurs. The work
is 67,144,320 filtered rows and about 3.4 million shared-buffer
hits, with zero shared reads in the reproduction. In a separate
timed plan this node used 8.647 ms per loop, about 6.23 of the
6.26 seconds for the full statement. The delivery-seat and
waiting-delivery indexes were available. The scans of the small
seat table and the sort of the returned rows were minor.

## Smallest change

Put the existing `team_start` scalar subquery inside an outer
`CASE WHEN d.kind = 'non_delivery' OR e.run_id IS NOT NULL
THEN (...) END`. That executes the lookup only for the cases
with a Team key while keeping the existing key expression.
Ordinary Message rows keep NULL. Reports and non-delivery notices
still look up the same Team-start facts. The expression is a
two-line change to the SQL and requires no migration or index.

On the same analyzed seed, the guarded plans retained the
primary-key strategy inside the subplan, with zero actual loops
for ordinary Messages. For a separate equivalence check, add a
synthetic Report and a synthetic non-delivery notice to the seed.
The original and guarded queries returned byte-identical ordered
rows for the whole Node (722) and a pane filtered with its window
(8). The guarded mixed plan ran the lookup twice. These are
PostgreSQL query checks on the disposable fixture. They establish
formation of rows and ordering. The implementation keeps small ordered
all-column comparisons in the regular SQLite and PostgreSQL suites.

The same query shape can run on an everyday Node reconnect.
Collecting normal table statistics can choose this plan, and
ordinary waiting Messages provide the NULL key. The effect
grows with the number of waiting Messages times the Event rows.
The measurements establish that exposure for the tested branch
and PostgreSQL version. Everyday run frequency and past plan
selection remain unmeasured.

## Evidence and reproduction

The opt-in plan regression uses a simpler seed with the same number of
Events and asserts the returned row count and Team-start lookup loops.
Point the URL below to a dedicated empty PostgreSQL 19 database. The test
creates its schema and runs ANALYZE and EXPLAIN there.

```sh
AZAMI_TEST_POSTGRES_DISPOSABLE=1 \
AZAMI_TEST_POSTGRES_WAITING_SQL_TRIAL_URL=postgres://postgres@127.0.0.1:5432/azami_waiting_sql_trial \
  cargo nextest run --locked -p azami-storage --lib --run-ignored only \
  -E 'test(waiting_delivery_large_postgres_plan)'
```

The query comes from the existing failure log for the writer
history trial. Its bound Node was the synthetic fixture Node,
the pane and window were both absent, and the two cutoffs used
the fixture clock and the Server's 30-day Report retention rule.
The `substr` position for `non-delivery:` was 14. The work used
the PostgreSQL 19 fixture and release seed from the earlier writer-history
reuse trial. The restricted archive below includes those seed inputs.
The complete plans include buffer use, estimate and actual counts.

- [Exact query](waiting-delivery-sql/query.sql)
- [Query with the guard](waiting-delivery-sql/query-with-guard.sql)
- [Fresh unguarded plan](waiting-delivery-sql/fresh-original.json)
- [Analyzed unguarded plan](waiting-delivery-sql/analyzed-original.json)
- [Analyzed guarded plan](waiting-delivery-sql/analyzed-guard.json)
- [All measured plans summarized](waiting-delivery-sql/plan-summary.tsv)
- [Ordered row equality](waiting-delivery-sql/ordered-comparison.tsv)

The restricted archive contains all JSON plans, bind values,
fixture statistics, the runner and seed inputs. Its SHA-256 is
`d6b5170d03b02968bfc8c9c72c20a191d388faf6632994890ec99311b45df48f`.
