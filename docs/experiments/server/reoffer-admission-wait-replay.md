+++
topic = "server"
date = "2026-12-20"
trial_kind = "diagnosis"
title = "Avoid replaying an unchanged Team while a reoffer waits for admission"
status = "On hold"
reason = "Awaiting paired counts from both storage backends."
revisit_when = "Compare a pending reoffer on the same history over one minute of polling on SQLite and PostgreSQL."
+++

# Avoid replaying an unchanged Team while a reoffer waits for admission

## Preregistration

Compare one normal Task reoffer while its current generation waits for
admission. Hold the Team history, seat, generation, observation,
connection and clock schedule fixed. In each sample, perform the
admission predicate at the 63 poll times in the first minute
(100 ms exponential backoff capped at 1 s, starting at 0 ms).
Drive the poll schedule without an actual minute of idle sleep.
Count full history reads and the Event rows they return separately
from scalar Ledger reads. The original arm starts each wait without
a recorded sequence and evaluates the existing full replay. The
candidate uses the confirmed sequence from offer assembly. Record
the initial replay for assembling the offer separately because it
occurs before polling in both arms. Preserve the waiting decision on
every poll and ensure a committed change invalidates the reuse.
Use the existing replacement-server fixture and extend its Team history
with 20,000 synthetic Message Events. Use the same persisted fixture
and test-profile executable for A/A and A/B with the two predicate
paths in one executable. The comparison is scoped to the admission
predicate, excluding other scans and RPC traffic.

Use sequential samples on disposable SQLite (tmpfs) and PostgreSQL
on one Linux development runner with the shared heavy-check queue.
Warm each arm once, then run one A/A pair and two A/B pairs with
alternating order. Count results must agree within A/A. Adopt if both
backends remove all full history reads during the unchanged wait and
the changed-history case retains the existing decision. A failed
fixture, disagreement between arms or unavailable backend is recorded.
Wall-clock, CPU and live Server performance are outside the trial.
