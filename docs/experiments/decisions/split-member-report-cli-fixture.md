+++
date = "2026-12-12"
area = "Tests"
title = "Split the Member Report CLI fixture"
status = "On hold"
experiment = "Inspect the Member Report CLI contract and run its SQLite and PostgreSQL 19.0 entry points at 6f3a6b49."
result = "The shared contract spans 1,316 lines. One run per backend passed in 24.86 seconds on SQLite and 18.20 seconds on PostgreSQL 19.0 under shared development load."
reason = "Extract the common fixture before splitting assertions by contract. Measure the existing deadline and replacement phases before proposing a speed change."
topic = "cli"
trial_kind = "wall"
revisit_when = "Measure the baseline Member Report CLI fixture on both databases with the same inputs, and separate the deadline and replacement phases before proposing a speed threshold or a fixture split."
+++

The [CLI smoke test](../../../apps/azami/tests/cli_smoke.rs) exercises
Member authentication, report replay, pagination, input abandonment and
server replacement. Preserve both database entry points, the observed
fault timing, and the input lease boundary. Compare the test inventory and
outcomes before and after splitting. The two timings are single
observations and do not establish a backend difference or a speed gain.
