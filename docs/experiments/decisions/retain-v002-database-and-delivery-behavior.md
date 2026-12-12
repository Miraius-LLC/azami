+++
date = "2026-12-12"
area = "Formation"
title = "Change the database or Delivery path for v0.0.2"
status = "Declined"
experiment = "Compare cross-machine Formation Delivery on PostgreSQL and SQLite using the same CLI workflow, pinned fixtures, same-database A/A baselines, and matched A/B pairs."
result = "Across 20 matched pairs per route, the PostgreSQL-minus-SQLite median for reservation to Receipt Event was −28 ms for Claude Code and +76 ms for Codex. Both magnitudes were within the observed A/A maximum pair differences on both backends."
reason = "The paired results do not establish a user-visible benefit from changing the database or Delivery path for v0.0.2."
details = "[Cross-machine Delivery measurements](../formation/cross-machine-delivery-latency.md#ledger-stage-breakdown)"
topic = "formation"
trial_kind = "latency"
+++
