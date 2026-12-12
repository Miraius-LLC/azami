+++
date = "2026-12-12"
area = "Formation"
title = "Defer Codex Delivery stage measurement to v0.0.3"
status = "On hold"
experiment = "Compare the Ledger interval from session bind to Receipt Event and inspect the fixed revision's Codex queue and Receipt paths."
result = "The Codex comparison medians were 1,984 ms on PostgreSQL and 2,184 ms on SQLite. The successful Azami path has no fixed two-second wait. The measured interval does not establish which stage accounts for the delay."
reason = "Measure session observation, queueing, and Receipt handling separately in the v0.0.3 follow-up before choosing an optimization."
details = "[Release decision inputs](../formation/cross-machine-delivery-latency.md#release-decision-inputs) · [v0.0.3 measurement plan](../../roadmap/v0-0-3.md#measurements)"
topic = "formation"
trial_kind = "diagnosis"
revisit_when = "Measure session observation, queueing, and Receipt handling independently on a pinned cross-machine Delivery fixture."
+++
