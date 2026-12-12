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
