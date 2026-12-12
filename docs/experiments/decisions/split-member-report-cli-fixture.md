+++
date = "2026-12-12"
area = "Tests"
title = "Measure baseline Member Report CLI fixture duration"
status = "On hold"
experiment = "Inspect the Member Report CLI contract and run its SQLite and PostgreSQL 19.0 entry points at 6f3a6b49."
result = "The shared contract spans 1,316 lines. One run per backend passed in 24.86 seconds on SQLite and 18.20 seconds on PostgreSQL 19.0 under shared development load."
reason = "The passing runs establish a baseline; one run per backend cannot establish a backend difference."
topic = "cli"
trial_kind = "wall"
revisit_when = "Repeat the same Member Report selectors on both backends under matched conditions and establish A/A spread. Measure the deadline and replacement phases separately while preserving the test inventory and fault assertions."
anchor = "baseline-timing-observation"
+++

The [CLI smoke test](../../../apps/azami/tests/cli_smoke.rs) exercises
Member authentication, report replay, pagination, input abandonment and
server replacement. Preserve both database entry points, the observed
fault timing, and the input lease boundary. Compare the test inventory and
outcomes before and after splitting. The two timings are single
observations and do not establish a backend difference or a speed gain.

## Baseline timing observation

The single-run elapsed times are retained as a baseline observation.
Any later fixture change needs a matched before-and-after comparison.
The proposal to split the fixture is a separate maintenance decision.
The [deadline test timing comparison](../check/worker-deadline-test-wait.md#results)
uses the same baseline and includes three sequential samples for each
revision of the two selected smoke tests.

| Method and outcome | Target | Baseline and candidate | Machine conditions | Result and sampling | Reason | Machine dependence | Original evidence (SHA-256) | Revisit conditions |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| One elapsed-time observation per backend for the existing Member Report fixture; **On hold**. | `apps/azami/tests/cli_smoke.rs:2473,2480,2495` at `6f3a6b49`. | Baseline `6f3a6b49`; no candidate was built. | Shared development load. The timing record does not give CPU range, VM status, concurrent workloads, or measured load. | SQLite 24.86 s and isolated PostgreSQL 19.0 18.20 s, one run each. A/A and A/B: Not measured; the two runs are not a paired comparison. | The runs passed and provide a starting point for a future fixture-cost study. They do not establish a backend difference. | Undetermined. | Historical timings are recorded above. Original timing log SHA-256: Unverified. | Run the same fixture and selectors on both backends with equal build and host conditions, and retain a matched A/A spread before trying a split. Measure the deadline and replacement phases separately. Keep the test inventory and fault assertions equal. No numerical speed threshold was registered for this observation. |
