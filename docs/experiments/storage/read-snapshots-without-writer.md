+++
date = "2026-12-16"
topic = "storage"
trial_kind = "latency"
title = "Use read snapshots for Team status, seat discovery and Message lookup"
status = "In progress"
reason = "Compare writer acquisitions and contention before selecting the candidate."
+++

# Read snapshots without the Ledger writer fence

## Preregistration

Compare the pinned `f83582b4` product with the candidate using the
[10,000-Event, eight-seat PostgreSQL 19 fixture](ledger-lock-contention.md).
Use release-profile archives, the same synthetic input and lock probe,
fresh disposable databases, and matched loopback HTTP. Run in baseline,
candidate, candidate, baseline order. For each run retain eight serial
commands and eight eight-caller waves after warm-up. Compare only commands
with matching successful outcomes. Record all trials, binary hashes,
loads, raw outputs, and SHA-256. Record fixture setup failures separately.

Accept only if both candidate runs reduce acquisitions from 2 to 0
for Team status, 4 to 2 for Message Command ID lookup and 5 to 4 for
Message send. The Progress write must still take two. For both send and
Progress, the lower baseline median of aggregate mixed writer wait must
exceed the higher candidate median by more than the absolute difference
between the two baseline medians and between the two candidate medians.
For each serial command use the difference between the two baseline
medians as the ordinary wall-time variation. A candidate median increase
larger than that boundary is a regression. The serial screen is coarse
because it samples two calls per operation per run.

Require the current revocation and seat-epoch checks, live observation
during reads, privacy of foreign Message outcomes and fenced writes to pass.
Do not adopt if any gate fails. The number of writer acquisitions is the
primary result. Shared-host latency values apply to the tested workload.

## Conditions

Pending.

## Results

Pending.

## Decision

In progress.

## Revisit conditions

Repeat on the same fixture and compare changes to the registered lock and
latency gates. Keep admission and outcome privacy checks in the trial.
