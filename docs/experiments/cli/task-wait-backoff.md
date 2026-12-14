+++
date = "2026-12-14"
topic = "cli"
trial_kind = "latency"
title = "Drain pending Task report pages before idle backoff"
status = "Adopted"
reason = "The deterministic eight-target regression passes the five-second observation gate only with global pending-page tracking."
+++

# Task wait pending-page backoff

## Preregistration

The requested gate was observation within five seconds after Result arrival,
with eight targets and one long report history. The regression was added and
run against the existing per-page policy before changing the policy. This
record was written after the runs; it is not a wall-clock benchmark.

## Conditions

Base: `3698932`, plus the pending Task wait implementation in this candidate.
Compare the per-page backoff policy with `TaskWaitState::has_unread_pages`
in `apps/cli/src/task_wait.rs`, used by `run_task_wait` in
`apps/azami/src/main.rs`. The committed regression
`long_history_with_empty_targets_observes_result_within_five_seconds` is the
reproduction fixture. Run `cargo test -p azami long_history_with_empty_targets
-- --nocapture` through the checkout's mise toolchain.

Tokio's paused clock, eight targets, seven empty histories, 150 previously
observed Progress reports on the other target, 50 reports per page, and a
Result arriving at virtual second one. Each simulated read takes one virtual
millisecond. Round-robin target visits, report state transitions, and polling
use production code; transport and credentials are not exercised. macOS host;
no wall-time or machine-speed claim. No live server or Worker is used.

## Results

| Policy | Samples | Virtual arrival-to-observation | Five-second gate |
| --- | --- | --- | --- |
| Latest page only | 1 | 10.650 s | Failed |
| All targets | 1 | 3.549 s | Passed |

A/A variation was not measured: this is a deterministic functional timing
fixture, not a statistical latency estimate. Production network latency and
server throughput were not measured. No stopped trial occurred.

Original numeric observations are retained in
[CSV](task-wait-backoff-samples.csv), SHA-256 `80cfc954930a9bc96b1337c9dd985d754983ef761edf40929bd4bbff7196d3a1`.
The failing test reported 10.65 s; the corrected test printed 3.549 s.

The removed legacy test only modeled 300 / 0.25 polls times five server calls,
or 6,000 calls. It did not exercise the previous implementation. Keep that
number as explanatory arithmetic, not measured evidence. The existing healthy
idle test exercises cached preparation and checks 481 reads plus four
preparation calls, or 485 calls in five virtual minutes.

## Decision

Adopt global pending-page tracking. Unvisited targets also prevent backoff.
Empty pages from other targets must not delay draining a pending page. Keep
round-robin fairness, the overall deadline, and idle backoff after catch-up.
A five-second virtual gate does not promise five-second wall-clock detection
when RPCs or history processing are slow.

## Revisit conditions

Revisit when pagination order, page size, transport retry behavior, or polling
changes. Measure actual server load separately if repeated large histories
become a production concern; this change adds no cursor or protocol feature.
