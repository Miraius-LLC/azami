+++
date = "2026-12-07"
area = "Dependency"
title = "tokio-cron-scheduler"
status = "Declined"
experiment = "Approach considered: use an independent scheduler for ledger-backed time limits in `docs/adr/0004-delivery-and-state.md:50`."
result = "Hypothesis: a separate scheduler could fire twice during replacement. Timing and failure frequency: not measured."
reason = "Tokio timers cover deadlines. A separate scheduler risks duplicate firing during replacement and splits scheduling state from the ledger. Revisit if a durable recurring schedule is needed and can use one source of truth."
+++
