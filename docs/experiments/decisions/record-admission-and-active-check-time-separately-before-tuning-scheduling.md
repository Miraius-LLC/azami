+++
date = "2026-12-07"
area = "Checks"
title = "Record admission and active check time separately before tuning scheduling"
status = "On hold"
experiment = "Baseline `98f5b9d`. Measure the shared entry in `.config/mise.toml:12` on a loaded 32-CPU development machine."
result = "Measured queue p50/p95/p99: 380/1,149/1,149 s (Series A, n=4) and 1,109/1,148/1,148 s (Series B, n=3)."
reason = "Start with low-effort timing instrumentation. Revisit scheduling with queue occupancy, active time, and fixed capacity."
details = "[Two independent series](../check/workspace-check-latency-v0-0-1.md)"
topic = "check"
trial_kind = "latency"
revisit_when = "Compare the shared check entry point at fixed scheduler capacity after measuring queue occupancy and active time separately."
+++
