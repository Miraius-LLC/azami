+++
date = "2026-12-21"
topic = "storage"
trial_kind = "diagnosis"
title = "Exclude unavailable Reports from coordinator handovers"
status = "Adopted"
reason = "The same fixture returned one deliverable Report instead of three waiting rows on both backends, and left the two unavailable rows untouched."
revisit_when = "Repeat the handover fixture if Report retention or the recipient-selection predicates change."
+++

# Report rows read during coordinator handover

## Preregistration

Compare the waiting Report lookup at `60b8aa5c` with the same lookup
restricted to bodies that still exist and are within retention. Keep
three Report rows waiting during a coordinator transfer. Keep one
deliverable body, one expired body still physically present, and one
purged body. Count the waiting candidates and the rows returned to the
offer withdrawal logic. Check that both unavailable rows keep their
original recipient and the deliverable Report follows the coordinator.

## Conditions

The target is `packages/storage/src/ledger/messages/direct.rs:230`;
the fixture is `packages/storage/tests/ledger.rs:3671`. Run the
`report_content_keeps_legacy_reports_readable_and_retries_the_original_body`
contract for SQLite and its PostgreSQL variant against a disposable local
PostgreSQL 19.0 database. The baseline count uses the old waiting-row
predicate on the same fixture. The candidate is the change containing
this record. Host load and machine affinity are Unverified.

## Results

| Backend | Waiting rows before the filter | Rows returned with the filter | Unavailable rows left unchanged |
| --- | ---: | ---: | ---: |
| SQLite | 3 | 1 | 2 |
| PostgreSQL 19.0 | 3 | 1 | 2 |

Each test had one handover fixture. These are structural row counts at
the query boundary, including the lookup the Server consumes.
Database heap and index visits, A/A timing variation, and elapsed time
were Not measured. The row counts are independent of timing variation
for this fixture.

[Observed counts](fixtures/report-retarget-rows/rows.tsv), SHA-256
`2d216f1968a213bbbfaeced31a842962f29e205ddb3e6dad24387cb72b1fa65e`.

## Decision

Apply the same availability predicate to recipient lookup and retargeting
so handovers neither load unavailable Report rows for dispatch nor update
them. Keep existing indexes and the delivery schema.

## Revisit conditions

Repeat the same fixture on both backends if Report retention or the
recipient-selection predicates change. Require that only the deliverable
Report is returned and retargeted.
