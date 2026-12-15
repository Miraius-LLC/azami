+++
date = "2026-12-16"
topic = "storage"
trial_kind = "cpu"
title = "Reuse one Team restoration per delivery candidate page"
status = "In progress"
reason = "Compare PostgreSQL transfer, CPU and foreground latency after avoiding repeated replay in one snapshot."
+++

# One Team restoration per delivery candidate page

## Preregistration

Use the [idle-history fixture](idle-history-reads.md), pinned baseline
`df164d9f`, and release builds with the same numerical probes. Keep
11,700 Events, three Worker streams and the same observation window.
Compare a 24-registration cell and a 64-registration cell, each with
four cancellation notices per Node. Run baseline then candidate for the
24-registration cell. Run baseline, candidate, candidate, baseline for
the dense cell. Use fresh disposable PostgreSQL 19 databases. Time ten
serial `team show` calls per cell after the 36-second idle window, keeping
Task list as the same alternating foreground control. Preserve raw
measurements, failure outcomes and SHA-256.

A candidate must load each distinct Team once per page for both scans
while preserving registration order, eligibility and fresh-read
behavior across snapshots. Use history reads, ingress and process CPU
for comparison. Report median and max foreground latency without
inferring a production percentile from ten calls. Observe residual
queries and estimate larger histories from the existing doubling
fixture. Terminal-result SQL filtering, polling frequency, and other
delivery scans are outside this change.

## Conditions

Pending.

## Results

Pending.

## Decision

In progress.

## Revisit conditions

Measure residual terminal pages before adding a SQL predicate. Increase
Team history and the number of distinct Teams per page independently.
