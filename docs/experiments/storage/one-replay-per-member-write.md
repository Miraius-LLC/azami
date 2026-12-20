+++
date = "2026-12-20"
topic = "storage"
trial_kind = "wall"
title = "Reuse one Team replay within a Member write transaction"
status = "In progress"
reason = "Compare duplicate history replay with reuse under the existing writer fence."
revisit_when = "Repeat on both backends if the writer path regains a full history read for these operations."
+++

# Reuse one Team replay within a Member write transaction

## Preregistration

Compare Message Prepare, and fresh prepared Task create, Result, and
close where one replay can be reused within the same writer transaction.
The candidate must still verify every seat candidate. Named destinations
must pin the active name allocation. Observation, Submit, restart hold,
input lease and commit checks must retain their existing boundaries.
Reconciliation and reoffer are outside the trial.

The structural measures are Team history replay count and Event rows
returned to storage in each operation. Record the time from acquiring the
writer to the completion of the database transaction separately from those
counts. Reuse must eliminate one full history read and replay for the
applicable operation with the same decisions and durable effects. Report a
timing improvement only when the median paired reduction exceeds the
largest absolute A/A difference. Discard no completed sample with a
comparable outcome.

Use a disposable Ledger with one Team, two current seats and approximately
20,000 Events. Share the fixture and instrumentation across the baseline
and candidate storage test builds. Compare the same entry points, options,
backend and toolchain, on one Linux development runner. Run one operation
at a time and use the shared queue. The fixture tests under
`ledger::messages::tests` supply SQLite and PostgreSQL runs. Record the
actual revisions, toolchain, fixture counts and load before sampling.
Warm each arm once. For each included operation and backend take five A/A
pairs followed by ten alternating A/B pairs. Stop and keep the evidence
on a fixture, result or record mismatch. Retain the existing rejection
and concurrent writer tests in both backends.
