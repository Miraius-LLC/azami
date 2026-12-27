+++
date = "2026-12-27"
topic = "cli"
trial_kind = "latency"
title = "Keep Picker Settings reads out of the first list"
status = "In progress"
reason = "Measure the first complete window list with the Settings details deferred."
revisit_when = "Repeat the same isolated overlay comparison when the first-list read or Settings scheduling changes."
+++

# Picker Settings opening

## Preregistration

Measure from opening the existing Herdr Picker plugin pane to the first frame
with both available fixture windows. The baseline is `be16b3e61`. A single
isolated Herdr host, SQLite Server, Worker, two available fixture windows,
and 80 columns stay fixed. Only the Picker executable varies. Use locked
debug builds, the monotonic clock, two warmups per build, six A/A pairs, and
ten A/B pairs with the first build flipped each pair. Close each overlay
before opening another. Keep aborted logs. A candidate slowdown within the
greater of 10 ms and twice the A/A median absolute difference meets the local
opening tolerance. One host and these samples leave small or rare effects
unresolved.
