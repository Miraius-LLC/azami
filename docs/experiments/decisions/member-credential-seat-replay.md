+++
date = "2026-12-12"
area = "Storage"
title = "Reduce writer occupancy during Member credential revalidation"
status = "Adopted"
experiment = "Measure the credential snapshot operation on SQLite and PostgreSQL with 1,000 and 10,000 Events. Compare an unchanged sequence with a single new Assignment after the seat read."
result = "At 10,000 Events the median paired reduction in excess writer occupancy was 102.370 ms on SQLite and 88.265 ms on PostgreSQL 19.0, with 96 calls per condition per build. Short-history replay equivalence passed on both databases."
reason = "The reduction exceeded the registered 20 ms threshold on both backends. Apply the committed suffix for ordinary Assignment and Report updates. Use full replay for other Events to retain established seating, Run end, and Receipt rules."
details = "../storage/member-credential-writer-hold.md"
topic = "storage"
trial_kind = "latency"
anchor = "trial-record"
+++

## Trial record

- **Adopted — incremental replay for ordinary Assignment and Report updates during Member credential revalidation.** Target: `packages/storage/src/ledger.rs:785` at baseline `7a1da718f614780abcda738f8d6629634ac9e6e7` and `packages/storage/src/ledger.rs:786` at candidate `33bdc3ca008a290f5134487aa242dbf647a68dbf` (landed as `9629f42136e7b549e4ee3b646ffe5cd9d1bcfc47`). The [writer hold record](../storage/member-credential-writer-hold.md#trial-records) preserves the machine and load, fixture, A/A noise, matched A/B counts and values in milliseconds, and the distinct fixture, executable and original process output SHA-256 values. At 10,000 Events the median paired reduction was 102.370 ms on SQLite and 88.265 ms on PostgreSQL 19.0. Both exceeded the 20 ms criterion and replay equivalence passed. Absolute timings depend on the tested machine and database; production latency and the effect of full replay were not measured by these cohorts.
