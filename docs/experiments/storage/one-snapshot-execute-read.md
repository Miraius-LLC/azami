+++
date = "2026-12-16"
topic = "storage"
trial_kind = "latency"
title = "Measure full Team history and reuse the Execute read snapshot"
status = "In progress"
reason = "The history decomposition and paired Execute comparison are preregistered."
+++

# Full Team history and the Execute read snapshot

## Preregistration

Use product baseline `d04231f8`, PostgreSQL 19 on disposable loopback
TCP, release builds, and the [census fixture](../cli/all-commands-census.md).
Seed one 11,800-Event Team with the same 24 registrations per Node,
three Worker peers, and synthetic observations. Use isolated archives
for measurement hooks. Record binary and fixture checksums, platform,
versions, and shared host load. Acquire the shared resource slot.

First, measure a single full-range PostgreSQL query on a warmed
connection in the same read snapshot for paired observations. Keep
12 pairs after one warm-up. Compare normal binary-row fetching with
PostgreSQL execution and binary serialization measured by EXPLAIN
ANALYZE. Treat fetch time subtracting the paired PostgreSQL execution
and serialization as a transfer and driver residual. Measure typed
row and Event decoding and Formation replay separately in the same
release process. Count rows and PostgreSQL DataRow bytes per Event
kind. Include validation of seating envelopes in decoding. Preserve
absolute timings and distinguish any residual from direct measurement.
Use the result to assess incremental reads, narrower projections,
and replay changes. These options are outside this implementation.

Then compare baseline and candidate using the same census arguments,
synthetic input and 11,800-Event seed. Use fresh databases with three
connected peers, one warm-up and 12 serial samples per command per
cohort, in baseline, candidate, candidate, baseline order. Inspect
Team show, Task list, Task read, satisfied Task wait and Member show.
Count full histories and rows, SQL, RPCs and connections. Compare wall
medians and maxima and use the two baseline runs for ordinary spread.
Keep the same authorizations, proof consumption, terminal Team and
late Receipt visibility. An eligible Execute should read one fewer
full history with unchanged RPC count. Preserve a separate wait
snapshot after any hold. Keep failures and exclusions in the record.

## Conditions

Pending measurement.

## Results

Not measured.

## Decision

Pending measurement and verification.

## Revisit conditions

Compare the same seed and command after any further changes to
placement history, report bodies, or the persistence projection.
