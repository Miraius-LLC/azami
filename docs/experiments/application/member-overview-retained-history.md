+++
date = "2026-12-30"
topic = "application"
trial_kind = "latency"
title = "Index Member overview records in one history pass"
status = "Adopted"
reason = "With 12,083 Events and 80 open Tasks, the median Member projection fell from 141.664 ms to 3.621 ms and Task order and latest Report selection matched."
+++

# Member overview on a retained Team history

## Preregistration

Repeat the production Member overview projection on a retained snapshot
with 80 open Tasks and 12,000 Progress Events, all for the first Task.
Measure seven iterations after creating and reading the SQLite fixture
and replaying the Run. Require that Tasks preserve assignment order
and that the latest Report remains attached to the correct Task and
Member. Test a single-pass projection if the baseline exceeds 50 ms.
Use the same fixture and output assertions for the candidate.

## Conditions

Target `member_overview` in `packages/application/src/member_status.rs`.
Product baseline `a2d9ea0ebdb85d02a82e0c52c16303d46bf06137`.
Baseline probe `769cacc7b7c7a7c82cc6f5a9b4a9d3425e8b54aa`; candidate probe `68ef9426bfdb27d91db1bbda27a09e820a5bfe89`.

Tests used an unoptimized Rust build on an arm64 macOS development host.
Shared host activity was allowed. The fixture has two seated roles and
12,083 Events, including the Team start and seating. Samples time only
the in-memory overview with the authorized Operator principal.
Storage population, reads, replay, client transport, and rendering
are outside the timing interval. The first baseline attempt did not
compile because the probe used an unavailable pool-close method. The
subsequent trial uses the existing storage test helper on both revisions.

## Results

| Revision | Samples | Median | Range | Over 50 ms |
| --- | ---: | ---: | ---: | ---: |
| Baseline | 7 | 141.664 ms | 137.015–146.945 ms | 7 |
| Candidate | 7 | 3.621 ms | 3.448–3.816 ms | 0 |

The seven samples are repetitions within one process on each revision.
Assignment order, latest report by Task and author, and empty report
positions matched the fixture assertions. The existing Member status
integration tests cover authorization, cancellations, and completed
Results.

[Raw probe samples](member-overview-retained-history.tsv), SHA-256
`74e9a90b58e44a23e2d1f96981b8403647d91792dc26aab38ac32799c4a87414`.

## Decision

Adopt a single history pass for the Member overview. The projection keys
Tasks and cancellations by the current assignee and filters visible
Reports before indexing by Task and author. The observed effect follows
from replacing one reverse scan per open Task with lookups. Magnitudes
depend on the number of open Tasks and history shape.

## Revisit conditions

Repeat with short histories and many seated Members if this projection
becomes a measurable part of status latency in ordinary Teams.
