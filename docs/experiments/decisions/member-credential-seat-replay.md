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
+++
