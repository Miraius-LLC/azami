+++
date = "2026-12-11"
area = "Storage"
title = "Index the report-body retention query"
status = "On hold"
experiment = "Compare the current join in `packages/storage/src/ledger/report_content.rs` with a retention index on representative SQLite and PostgreSQL ledgers. Include large live sets with no expired rows and backlogs with expired rows."
result = "Inspection found that the bounded delete can still scan live report content when no rows are expired. Query plans, latency, and write overhead: not measured."
reason = "The batch already bounds deletions. Before adding a migration and write amplification, measure the query against the current two-second budget and include the cost to ledger writes. Revisit if scans approach the budget or expired content regularly remains after cleanup."
topic = "storage"
trial_kind = "diagnosis"
revisit_when = "Compare the current join and a retention index on SQLite and PostgreSQL with large live sets and expired backlogs. Revisit if scans approach two seconds or expired content regularly remains after cleanup. Measure the effect on Ledger writes."
+++

## Trial record

- **On hold — inspect the report-body retention scan before prototyping an index.** Target: `packages/storage/src/ledger/report_content.rs:148` at `cc97b876933bf59115040e80b33cfcf979f6232d`; there was no index prototype or candidate commit. No machine conditions recorded. Result: the SQL limits the number of deleted rows, but inspection found that it can still scan live report content with no expired rows. Query plans, elapsed time, write cost, A/A and A/B: Not measured (zero pairs). Reason: the existing batch bounds deletions, and an additional index would add maintenance to Ledger writes. Machine dependence: undetermined until both backends are measured. Original: the target SQL is tracked in Git; no raw timing output was produced. Revisit with the existing join and a retention index on SQLite and PostgreSQL using the same large live-only sets and expired backlogs. Time `purge_expired_report_bodies` against the two-second budget at `apps/server/src/lib.rs:48`, check for expired bodies left after cleanup, and measure Ledger write overhead. Reopen if scans approach the budget or expired bodies regularly remain after cleanup. A numerical limit on additional write cost was not recorded.
