+++
date = "2026-12-29"
topic = "herdr"
trial_kind = "latency"
title = "Compare concurrent dedicated Codex probe limits"
status = "Declined"
reason = "With the sustained CPU contention fixture at 45 ms, four probes reduced median ready windows from seven to four. The later churn improvement did not remove this regression."
revisit_when = "Repeat the matched 16-window sweep under both load patterns after changing scheduling. Require no median readiness loss at 45 ms under either load pattern."
+++

# Compare concurrent dedicated Codex probe limits

## Preregistration

Compare one, four, eight, and sixteen concurrent probes of sixteen distinct
windows. Sixteen is the unbounded control for this fixture. Each window returns
one root from the same mock protocol, with a fixed reply delay of 5, 45, or 70 ms
and independently scheduled responses. Use an absolute 2 s sweep and a 150 ms
per-probe limit. Use the actual Worker `codex_loaded_conversation` at
`4ac848797:apps/worker/src/delivery.rs:3317` and separately verify the Herdr
refresh integration. Count RPCs received by the mock, including initialize,
loaded-list, and read, through cutoff. Count a root only if qualification
completes within the sweep deadline. Report wall time and process CPU cost
(instructions retired and user/system CPU time). The instrumented process
also hosts the mock; its CPU values include mock and test overhead.

Run five observations per limit, reply delay, and CPU condition with rotated
ordering. Run one sweep at a time. In the contention arm, spawn one spinning
thread per logical CPU under the heavy-check slot and stop within 60 s per
cohort. Compare no induced load and all-core induced load. Watch for increased
deadline misses and total RPCs when widening the limit. A cap should improve
qualifications under pressure while limiting concurrent requests.

## Conditions

Apple Silicon macOS, one local test binary, distinct private Unix sockets
and WebSockets, and an isolated Cargo target built with test debugging and
incremental compilation disabled. The stdio-free fixture initializes actual
Worker sockets but launches neither the full Worker nor Herdr for this trial.

## Results

The isolated Worker compile and the complete matrix passed. Each of the 24
conditions has five samples. The load driver used ten logical CPUs for each
contention cohort and joined all ten threads before returning. The first
driver attempt stopped before recording its first sample because a resource
label parser rejected the host's whitespace. An isolated diagnostic
confirmed the output format before the rerun.

All timings and resource values below are medians except for the indicated
minimum/maximum and sweep maximum. With five samples, nearest-rank p95 and
p99 are both the maximum and are descriptive. CPU time combines user and
system values from the test process rounded by macOS time to 10 ms. Retired
instructions are from that process, which includes the fixture server.
Five repeated observations of each condition show within-cell variation.

| Load | Reply delay (ms) | Concurrency | Ready (min–max) | Sweep (ms) | Sweep max (ms) | RPCs | CPU (ms) | Million instructions |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| idle | 5 | 1 | 16 (16–16) | 391.5 | 393.0 | 48 | 50 | 124.2 |
| idle | 5 | 4 | 16 (16–16) | 103.4 | 107.8 | 48 | 40 | 121.7 |
| idle | 5 | 8 | 16 (16–16) | 55.9 | 65.3 | 48 | 20 | 123.0 |
| idle | 5 | 16 | 16 (16–16) | 36.0 | 40.9 | 48 | 20 | 126.0 |
| cpu | 5 | 1 | 16 (16–16) | 491.9 | 572.9 | 48 | 40 | 124.9 |
| cpu | 5 | 4 | 16 (16–16) | 104.7 | 195.6 | 48 | 20 | 123.0 |
| cpu | 5 | 8 | 16 (16–16) | 63.8 | 92.6 | 48 | 20 | 123.6 |
| cpu | 5 | 16 | 16 (16–16) | 38.0 | 44.5 | 48 | 20 | 125.4 |
| idle | 45 | 1 | 12 (11–13) | 2002.7 | 2003.5 | 41 | 80 | 114.9 |
| idle | 45 | 4 | 16 (14–16) | 615.1 | 617.1 | 48 | 60 | 123.5 |
| idle | 45 | 8 | 14 (1–16) | 318.9 | 328.9 | 48 | 50 | 125.0 |
| idle | 45 | 16 | 0 (0–15) | 173.3 | 180.3 | 48 | 40 | 124.9 |
| cpu | 45 | 1 | 7 (5–8) | 2002.2 | 2029.4 | 41 | 50 | 113.1 |
| cpu | 45 | 4 | 4 (4–12) | 617.1 | 622.8 | 48 | 30 | 121.9 |
| cpu | 45 | 8 | 8 (0–8) | 319.0 | 348.9 | 48 | 20 | 122.8 |
| cpu | 45 | 16 | 0 (0–16) | 159.5 | 160.1 | 48 | 20 | 124.3 |
| idle | 70 | 1 | 0 (0–0) | 2001.5 | 2002.5 | 38 | 70 | 108.9 |
| idle | 70 | 4 | 0 (0–0) | 623.5 | 630.6 | 40 | 40 | 120.2 |
| idle | 70 | 8 | 0 (0–0) | 320.3 | 360.4 | 38 | 40 | 118.9 |
| idle | 70 | 16 | 0 (0–0) | 167.5 | 171.5 | 32 | 30 | 117.9 |
| cpu | 70 | 1 | 0 (0–0) | 2002.1 | 2002.8 | 33 | 30 | 104.8 |
| cpu | 70 | 4 | 0 (0–0) | 626.3 | 635.0 | 36 | 20 | 116.7 |
| cpu | 70 | 8 | 0 (0–0) | 313.8 | 320.2 | 32 | 20 | 115.2 |
| cpu | 70 | 16 | 0 (0–0) | 160.2 | 166.1 | 32 | 20 | 116.5 |

At 5 ms, every limit qualifies all sixteen windows with 48 requests. At
70 ms none qualifies, since even three sequential RPC responses require
210 ms and the per-window deadline is 150 ms. At 45 ms under contention,
limit four retains a minimum of four ready windows, while the limit of eight
and the unbounded control both include a sweep with no ready windows.
The tested limit of four is a conservative candidate. Relative to the
serial arm, the contention cohort at 45 ms also has a lower median ready
count, 7 → 4, which limits the claim. This fixture exercises replicated
root-only windows at the same delay. The integration regression separately
uses fourteen slow windows followed by one immediate reply.

At 45 ms under either load, all concurrent variants send 48 requests for
16 windows, while the serial arm sends a median of 41 before cutoff.
The widened limit reaches more windows but issues no additional query
within an individual root probe. At 45 ms under contention, limit four
increases the process instruction count from 113.1 million to 121.9 million
and decreases coarse CPU time from 50 ms to 30 ms. The experiment does not
establish unchanged CPU work or unchanged RPCs per sweep. The independent
matrix omits Herdr snapshot reads, foreground discovery, and duplicate checks.

The [protocol fixture](fixtures/codex-probe-concurrency/probe.rs),
[load driver](fixtures/codex-probe-concurrency/driver.rs), and
[raw sweep results](fixtures/codex-probe-concurrency/sweeps.csv) provide
the matched protocol and measurement inputs.

## Decision

Declined. At 45 ms in the ten-thread sustained contention fixture, the
four-probe candidate lowered the median number of qualified windows from
seven to four. The separate churn and mixed-delay trials favored four, while
the sustained-load regression remained open. The parallel implementation
is a retained prototype and is excluded from the release.

## Revisit conditions

After changing scheduling, repeat the 16-window fixture under both sustained
CPU load and oversubscription with churn. Require no median reduction at
45 ms against serial in either condition. Check that the mixed late-window
case improves without raising RPCs per completed probe or comparable median
App Server response latency by 20% or more. Include the late-window,
duplicate, and cross-window proof regressions.

Artifact SHA-256 values:

- probe.rs: `0ad62d5d19e2715149c12d8d2ad0fc8a2d3960c5d8aaccf037563ff191bfb8e7`
- driver.rs: `021f6505270a91f104a9e69f0405c49a5f4a53b4680792cc09ce889a1bb2f00b`
- sweeps.csv: `94680da8e3786e37e1cef6bb11afd39d5f331f382b185766eda5f23b8513be27`

## Oversubscription and short-lived processes

### Preregistration

Repeat the same 16 root-only windows, three reply delays, four limits and
five observations per case using the same pinned Worker test executable.
This condition tests sustained oversubscription and short-lived processes
together. Use twelve sustained spin threads on ten available cores and four
parallel lanes of processes that each burn CPU for approximately one second.
Turnover durations are 850, 950, 1,050 and 1,150 ms by lane. The load is controlled
and time-limited per delay cohort. The same resource observer measures the
test process and its in-process mock. The separate load supervisor stops the
sustained work and reaps all short-lived processes before exiting.

This repeat probes sensitivity of the concurrency cap. It does not establish
what triggered an operational incident. The model preserves the local test
host and matches a load ratio and process-turnover pattern; core architecture,
background activity and production reply delays are uncontrolled.

### Results

All 60 sweeps completed. The same executable digest was verified before
running the added cohort. All 12 sustained load threads were stopped and
joined, and all 4 short-process lanes were reaped, for each reply delay.

| Reply delay (ms) | Concurrency | Ready (min–max) | Sweep (ms) | Sweep max (ms) | RPCs | CPU (ms) | Million instructions |
|---|---:|---:|---:|---:|---:|---:|---:|
| 5 | 1 | 16 (16–16) | 379.5 | 403.2 | 48 | 50 | 124.9 |
| 5 | 4 | 16 (16–16) | 104.5 | 116.9 | 48 | 20 | 123.0 |
| 5 | 8 | 16 (16–16) | 68.2 | 71.0 | 48 | 20 | 123.5 |
| 5 | 16 | 16 (16–16) | 41.9 | 44.3 | 48 | 20 | 125.4 |
| 45 | 1 | 13 (13–13) | 2002.8 | 2019.3 | 42 | 50 | 114.8 |
| 45 | 4 | 16 (12–16) | 596.2 | 603.0 | 48 | 30 | 123.4 |
| 45 | 8 | 16 (11–16) | 310.5 | 317.3 | 48 | 20 | 124.3 |
| 45 | 16 | 0 (0–9) | 164.4 | 164.8 | 48 | 20 | 124.1 |
| 70 | 1 | 0 (0–0) | 2002.2 | 2003.0 | 39 | 40 | 111.8 |
| 70 | 4 | 0 (0–0) | 615.9 | 621.6 | 48 | 20 | 122.1 |
| 70 | 8 | 0 (0–0) | 311.4 | 320.6 | 41 | 20 | 121.3 |
| 70 | 16 | 0 (0–0) | 157.4 | 163.3 | 43 | 20 | 122.8 |

At 45 ms, limits four and eight tie at a median of sixteen ready windows.
Their minima are twelve and eleven respectively; the serial arm always
qualifies thirteen. Unlimited concurrency has a median of zero and qualifies
zero in four out of five trials. At 5 ms all windows qualify, while at
70 ms none qualifies. Relative to the earlier ten-thread load trial, the
45 ms qualification medians shift despite a higher commanded load. The
load pattern changes both oversubscription and turnover, and the test does
not isolate the effect of either factor.

At 45 ms, limit four raises median RPCs from 42 to 48 and test-process
instructions from 114.8 to 123.4 million. Coarse CPU time falls from 50 to
30 ms. The count of requests for completed root probes remains three.
Four is a candidate cap because it avoids whole-sweep rejection in this
trial and in the earlier 45 ms contention cohort. It does not guarantee
more qualified windows than serial in every run.

The [load supervisor](fixtures/codex-probe-concurrency/churn.rs) wraps the
original driver and leaves its measurement binary and resource observer
unchanged. [Sweep samples](fixtures/codex-probe-concurrency/churn-sweeps.csv)
and [load cleanup rows](fixtures/codex-probe-concurrency/churn-load.csv)
retain the measurements and process turnover.

Artifact SHA-256 values:

- churn.rs: `5a1872c8400b85712961f29d8f565b5017345a7fb86dbb855e5df8a614612565`
- churn-sweeps.csv: `5bbc5dc09d3b57162d6b3910cdb0e4066cd1878f71c2f8f1f3f78d216e8947fd`
- churn-load.csv: `1f1e5fa6a51207a4b708c52423fc7f7212288b715e672b696d6139a83c856c82`

## Adoption gate under oversubscription and churn

### Preregistration

Hold load and fixture constant across ten matched rotated groups of limits
one, four and eight. Retain the previous 12 sustained threads on ten cores and
four roughly one-second CPU process lanes. Use three cohorts: uniform 45 ms
or 70 ms for each App Server reply, and fourteen early windows whose read
reply takes 200 ms, followed by two fast windows. In the mixed cohort all
initialization and list replies, and the last two read replies, have a 5 ms
delay. The slow read exceeds the 150 ms cutoff regardless of preceding calls.
The mixed cohort therefore permits a matched comparison of initialize/list
latency even when no slow read completes.

Use an instrumented test build of the actual Worker qualifier. Record
monotonic time just before sending each RPC and when its matching answer is
parsed. Count issued RPCs per window and all ready windows within the 2 s
deadline. Compare median round-trip latency by method and an overall median
among comparable replies. The mixed comparison excludes the fast read reply
from the cross-limit median if the serial arm never reaches it. Missing
answers are censored and retained in request counts. Record sweep time and
process CPU work. Separate the fixture response latency from production
latency, and do not infer a connection to an operational incident.

Require a clear improvement in qualified windows at 45 ms and in the mixed
cohort, no loss in the uniformly slow 70 ms control, no extra RPC in a probe
with the same progress, and less than 20% increase in median response time.
An all-timeout control cannot gain readiness under a 150 ms cap.

### Results

The three cohorts completed 90 sweeps. All sustained workers and all four
short-process lanes stopped at the end of each cohort. Every cell has ten
observations. “Better/tied/worse” compares ready counts within each matched
group. App Server RTT is pooled over matching comparable replies. At 70 ms
there are no completed read replies. In the mixed cohort, matched comparisons
use initialize and list in both arms. The two fast read replies have no
serial counterpart. Request totals include requests whose replies timed out.

| Reply delay (ms) | Concurrency | Ready (min–max) | Better/tied/worse | Median RTT (ms) | RTT change | Median RPCs | Max RPCs/window | Median sweep (ms) | Million instructions |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 45 | 1 | 12 (11–13) | 0/10/0 | 47.470 | 0.0% | 42 | 3 | 2003.7 | 113.0 |
| 45 | 4 | 16 (12–16) | 10/0/0 | 47.930 | 1.0% | 48 | 3 | 594.4 | 122.0 |
| 45 | 8 | 16 (0–16) | 6/1/3 | 48.466 | 2.1% | 48 | 3 | 309.8 | 122.6 |
| 70 | 1 | 0 (0–0) | 0/10/0 | 72.404 | 0.0% | 39 | 3 | 2003.1 | 109.7 |
| 70 | 4 | 0 (0–0) | 0/10/0 | 72.359 | -0.1% | 46.5 | 3 | 617.0 | 119.9 |
| 70 | 8 | 0 (0–0) | 0/10/0 | 73.227 | 1.1% | 45 | 3 | 312.6 | 119.3 |
| 14 × 200 + 2 fast | 1 | 0 (0–0) | 0/10/0 | 6.892 | 0.0% | 41 | 3 | 2002.6 | 110.3 |
| 14 × 200 + 2 fast | 4 | 2 (2–2) | 10/0/0 | 7.204 | 4.5% | 48 | 3 | 617.2 | 120.2 |
| 14 × 200 + 2 fast | 8 | 2 (2–2) | 10/0/0 | 7.634 | 10.8% | 48 | 3 | 314.7 | 121.0 |

Four qualifies more windows in all ten 45 ms pairs and all ten mixed pairs.
All probes time out in the 70 ms control. No probe starts more than three
RPCs, and no response class requires a retry. The largest increase in the
matched response median at limit four is 11.5% in the mixed cohort. Eight
has three 45 ms pairs with fewer ready windows and one mixed pair with
a 25.2% increase in median response time.

Total sweep RPCs can increase because more windows are reached. At 45 ms,
four goes from 42 to 48 median RPCs and from 113.0 to 122.0 million median
instructions, while coarse CPU time falls from 50 to 20 ms. The churn cohort met its local gate at a limit of four. The sustained-load
regression remains the release decision. The fixture measures App Server
round trips and excludes Herdr discovery and recheck cost. The Herdr test
separately verifies that the fast window is reached after fourteen slow ones,
with window-bound evidence and duplicate behavior preserved.

To reproduce the measurement, include
[the gate probe](fixtures/codex-probe-concurrency/gate_probe.rs) next to the
Worker's `native_input` module under `#[cfg(test)]`. Call
`gate_probe::trace_request(json)` at the start of `CodexConnection::send`
and `gate_probe::trace_reply(&value)` just before a matching reply returns
from `read_matching`, both under `#[cfg(test)]`. Build the lib test binary
and pass it to the [gate driver](fixtures/codex-probe-concurrency/gate_driver.rs)
under the same load supervisor. Arguments after the test binary are
`45`, `70`, or `200` (mixed). The
[raw gate results](fixtures/codex-probe-concurrency/gate-sweeps.csv) include
the per-window counts and pipe-separated `pane:method:microseconds` entries
for completed response measurements.

Artifact SHA-256 values:

- gate_probe.rs: `0976976f03e0ca020c964c0eaad3fe120c219396e6e090287d7716c180a18897`
- gate_driver.rs: `ed2594fd0238d917e8597f29761b41dff9505f1003a775071a15157306e3b166`
- gate-sweeps.csv: `bb0b5986111d8559e4a40e467e6de0c10e845ac49e86ddf285d57a7c899240bc`

### Retained prototype verification

The retained prototype uses four simultaneous probes for a live multi-window
Herdr observation sweep. The split and concurrency commits are
`863265b494c1428b8c24d02ab37f56968333679d` and
`e38553acdc3cb47f478dcd1b50912fa97f7c2466`. The mixed regression reaches the ready last window after fourteen
timeouts, with separate proofs for each window and ordered application.
Duplicate conversation IDs still block move verification. Explicit selection
and live single-window observation retain the serial path and existing
budgets. The movement verifier and lifecycle snapshot retry are outside the
parallel phase. Existing wait handles for a changed App Server are replaced
when applying that window's result, before any subsequent readiness poll.

The unchanged scheduler missed the window in all three refreshes of the
deterministic regression test. The candidate qualified it in all three.
The duplicate and window evidence control passed. The final Herdr lib run
passed 118 tests with one ignored, and the Worker lib run passed 293 with
eight ignored. Workspace formatting and Clippy with warnings denied in both
crates passed. The CPU fixture's subprocesses were reaped before the load lane
was released.
