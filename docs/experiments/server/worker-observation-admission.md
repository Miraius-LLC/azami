+++
date = "2026-12-21"
topic = "server"
trial_kind = "latency"
title = "Attribute Worker admission waits to seated-window reads"
status = "Adopted"
reason = "Skipping the seat read for unchanged Snapshots cut paired admission-wait p95 by 9.23–9.53 ms, beyond the 1.04 ms A/A spread."
+++

# Attribute Worker admission waits to seated-window reads

## Preregistration

- **Question.** How much of shared admission hold and cross-Node wait comes from
  reading seated-window IDs? The target is the production
  `apps/server/src/workers.rs:1373` ReportObservations handler and
  `packages/storage/src/ledger/messages/direct.rs:601` seat projection read.
  The 2026-12-20 [projection study](worker-observation-projection.md) covers
  observation projection cost, not this contended read.
- **Revisions.** Baseline `1cccefc1`. The measurement build adds test-only
  timestamps and an HTTP harness. A enables the window-loss renderer. B
  disables it in the harness to bound the gain of removing this read from
  the unchanged-snapshot path. B is a diagnostic control. It does not
  evaluate correctness of moving real loss handling.
- **Fixture.** A 12-Member Team with two seated windows per Node across six
  authenticated Nodes on a fresh disposable PostgreSQL 19 database.
  Each wave issues one identical-shape, increasing-sequence Snapshot per
  Node, concurrently, over loopback. Windows and sessions stay live and
  unchanged so no loss notice should be produced. The synchronized waves
  deliberately stress cross-Node contention. They do not estimate the
  production frequency of aligned Snapshots. Measure the wall time before
  and after the admission acquisition, the seat read, and the admission
  release. Validate all accepted sequences and all 12 projected seats.
- **Sampling.** Five warm-up waves and 20 measured waves per cohort
  (120 requests). Run in order A1, A2, A3, B1, B2, A4 on fresh identically
  seeded databases, with two A/B pairs in alternating order after A/A.
  Preserve failures and exclude only incomplete cohorts. Report p50, p95,
  and p99 and ratios of aggregated time. Compare control effects with
  the A1/A2 spread. One run per cohort fits the shared check budget.
- **Decision.** Prototype moving the read only if both A/B pairs improve
  cross-Node admission wait p95 by at least 2 ms and 20%, beyond the A/A
  spread. Otherwise retain the current code pending independent review.
  Report hold attribution even when the improvement is below that
  practical threshold. The control cannot justify shipping a behavior change.
- **Environment.** macOS Server and local PostgreSQL 19 container,
  Cargo test profile with the repository-pinned toolchain. The Server and
  DB run on the same shared workstation. Use the shared heavy-check queue,
  run cohorts serially, and record background load and binary/fixture
  digests. No production database or environment is used.

### Candidate preregistration

The control passed the 2 ms and 20% screening threshold in both pairs.
The candidate will skip the read only when all windows tracked by the
current projection are present in the incoming Snapshot, or when it
establishes a new baseline. Preserve the existing seat read and final
writer checks whenever a tracked window can have disappeared. Compare
the actual candidate (renderer enabled in each cohort) with the baseline
in A5/C1 and C2/A6 order, using the original workload, warm-up, sampling,
and decision threshold. Run the existing window-loss behavior tests,
including reappearance and windows without identities. A read for a
possible loss can still contribute to admission wait.

## Conditions

- Apple M5 Pro, 18 logical CPUs, macOS 27.3, Rust 1.100.1.
  PostgreSQL 19.0 ran in a local Linux VM with two vCPUs and about 4.8 GiB
  of memory. Cohorts ran serially in the shared check queue while other
  work occupied other slots. The one-minute host load was 29.58 for the
  control series and 23.19 for the candidate series. Compare within
  each pair. The absolute times are machine- and contention-dependent.
- Baseline product revision `1cccefc19c9779a2c1ac5db629543e79ff0a2979`,
  with [the test harness](worker-observation-admission/harness.patch).
  Candidate product source is the commit containing this record.
  Apply only the harness hunk for `team_directory_tests.rs` to the
  candidate, then apply [candidate timing](worker-observation-admission/candidate-timing.patch).
  Both harness builds use Cargo's test profile. In the skipped path,
  the seat-phase timer includes the in-memory eligibility decision.
- Build with `cargo test --locked -p azami-server --lib --no-run --message-format=json`.
  Use the `azami_server` test executable reported by Cargo. In a fresh
  disposable DB per cohort, set `AZAMI_TEST_POSTGRES_DISPOSABLE=1` and
  `AZAMI_TEST_POSTGRES_URL` to that database, set `AZAMI_H6_MODE=A`
  (or `B` for the renderer-off control), and invoke:

  ```sh
  "$test_binary" --exact --ignored --nocapture \
    workers::team_directory_tests::measure_seated_window_admission
  ```

- The first setup stopped before timing when the seat projection had
  no remembered window IDs. Setup then used `remember_direct_window`
  for each verified seat, and confirmed two IDs per Node before
  running any measured wave. The [stopped fixture output](worker-observation-admission/initial-fixture-stop.txt)
  contains zero measurements. No completed cohort was excluded.

## Results

Each cohort accepted all 150 Snapshot RPCs. The table excludes the first
30 warm-up requests. Each cell shows p50 / p95 / p99 in milliseconds.
Seat share is summed seat-phase time divided by summed admission hold
time, rather than time added directly to each waiting request. Tail
percentiles are descriptive for 120 observations per cohort.

| Cohort | Admission wait (ms) | Seat phase (ms) | Admission hold (ms) | Seat share of hold |
| --- | ---: | ---: | ---: | ---: |
| A1 | 7.629 / 17.554 / 21.404 | 1.907 / 2.776 / 3.078 | 2.990 / 4.183 / 4.748 | 63.9% |
| A2 | 9.208 / 18.597 / 20.921 | 2.221 / 2.891 / 3.099 | 3.462 / 4.388 / 4.549 | 64.5% |
| A3 | 7.762 / 17.098 / 18.065 | 1.999 / 2.412 / 2.590 | 3.111 / 3.678 / 4.016 | 64.6% |
| B1 | 3.376 / 6.665 / 7.429 | 0.000 / 0.000 / 0.000 | 1.167 / 1.449 / 1.548 | 0.0% |
| B2 | 3.423 / 6.779 / 8.147 | 0.000 / 0.000 / 0.001 | 1.179 / 1.542 / 1.770 | 0.0% |
| A4 | 7.435 / 16.220 / 17.744 | 1.960 / 2.317 / 2.446 | 3.036 / 3.477 / 3.698 | 64.0% |
| A5 | 5.555 / 13.031 / 15.250 | 1.448 / 1.932 / 2.068 | 2.328 / 2.936 / 3.093 | 63.9% |
| C1 | 1.827 / 3.803 / 4.258 | 0.008 / 0.010 / 0.011 | 0.636 / 0.833 / 1.056 | 1.2% |
| C2 | 2.252 / 4.569 / 4.879 | 0.009 / 0.012 / 0.013 | 0.758 / 1.010 / 1.071 | 1.2% |
| A6 | 6.090 / 14.098 / 14.431 | 1.651 / 2.050 / 2.207 | 2.619 / 3.099 / 3.335 | 63.8% |

A/A wait p95 spread was 1.043 ms (17.554 to 18.597 ms). In the control
pairs the read accounted for about 64% of the held time, and the
renderer-off control reduced wait p95 by 10.433 and 9.441 ms.
With loss detection enabled, the actual candidate reduced wait p95
from 13.031 to 3.803 ms (9.228 ms, 70.8%) and from 14.098 to 4.569 ms
(9.529 ms, 67.6%). Both differences exceeded the A/A spread and the
preregistered threshold. The tests behind these measurements verified
Snapshot sequence and seat counts. Loss-notice correctness used the
normal observation and seating tests separately.

### Originals

| Artifact | SHA-256 |
| --- | --- |
| [control-samples.csv](worker-observation-admission/control-samples.csv) | `e8840a15cd1695d0f53762e1bb252abbc4550e1c4948b89aae47f382975bfaf7` |
| [candidate-samples.csv](worker-observation-admission/candidate-samples.csv) | `2c3ce2077fdd645e3de92879f9356b1a5439257975fa5ae6a9baf36e20879adc` |
| [load.csv](worker-observation-admission/load.csv) | `cdbf02538471a48c8059837265032f51ac2150f1270404c35c0324354317257a` |
| [harness.patch](worker-observation-admission/harness.patch) | `f1d813273913821263b246c956e05e6bf76f6dddfbae82b71b63ef626bca8b03` |
| [candidate-timing.patch](worker-observation-admission/candidate-timing.patch) | `30259083bf1e74e8ac8bf8f13653477b2819ec6a07e4bdc3bbed67a4105d7d87` |
| [initial-fixture-stop.txt](worker-observation-admission/initial-fixture-stop.txt) | `7d201d608f5de64729ce80b043a003ea342631ba0bb577401c0ae1fe42e6e5f3` |
| Baseline test executable | `6fe44ba5acdd55b65a2297c8889dccc4ff6987eee0eadae99288203dbfda31c2` |
| Candidate test executable | `a97f0a1eecfeeae8045718a483e309dd54a2a5164767f7b6f6599d31c146a703` |
| Stopped fixture executable | `7b76fa17cad293dabb89b1e5e685fe0172127f35d1e302ff1480f52966845d19` |

The tracked CSV files preserve every timing line, including warm-ups,
with its cohort label. The large test executables can be rebuilt using
the recorded source and command. The isolated PostgreSQL container and
its synthetic databases were removed after verification.

## Decision

Adopt the read bypass for initial and unchanged Snapshots. When any
tracked window is absent, the current seat projection read, reconciliation,
and final writer confirmation still run. Unknown pane IDs continue to
defer notices. Skipping a read for stable layouts reduces admission
contention without removing seat verification for actual losses.

## Revisit conditions

Measure the same wait p95 under representative pool contention and
production Snapshot cadence before further changing the possible-loss
path. Reuse the paired 2 ms and 20% threshold and check that delayed or
reappearing windows do not create a notice.
