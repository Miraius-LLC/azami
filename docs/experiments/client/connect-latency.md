+++
date = "2026-12-08"
topic = "client"
trial_kind = "latency"
title = "Compare the shared Connect client with direct stubs"
status = "On hold"
reason = "The paired median and p95 stayed within loopback A/A variation."
revisit_when = "Repeat the fixed cold, warm, and recovery workloads under controlled load and compare paired median and p95 against the preregistered A/A p95."
anchor = "trial-record"
+++

# Shared Connect client latency

Compare the shared client with a caller using generated Connect stubs directly.
The question is whether the shared client adds observable latency to equivalent
calls over a loopback connection. Use the client implementation at `9cd83c0`
for both arms. Use harness revision `ab9c76c1` to run the comparison.
That revision includes the test entry point around the client baseline.

## Plan

- Keep the fixture, input, bearer credential, wire version, transport, deadlines,
  and recovery delay identical. Vary only the use of the shared client versus
  direct generated stub calls. Use an ordinary local debug test build and a
  single Tokio runtime thread with one caller at a time.
- Measure three operations: a cold connection and handshake, an ordinary unary
  Run start after warm-up, and an eligible Run start that loses its first
  response after commit. The normal measurement includes the per-operation
  handshake. Inside each attempt the handshake and Run start share a transport.
  Each operation opens a fresh pool, including during the warm series.
- Require equal encoded replies and the expected handshake, request, and
  simulated commit counts for every sample. Require the original request and
  bearer on replay. Abort on a mismatch, unexpected failure, or expired budget.
- Warm up both arms before each series. Take 100 samples per arm for each
  operation in A/A, then 100 per arm in A/B. Alternate arm order by pair.
  Report nearest-rank p50, p95, and p99 in milliseconds. Compare the A/B p95
  increase and median paired increase against the p95 of absolute paired A/A
  differences for that operation. Investigate a repeatable increase beyond the
  noise bound before drawing an adoption conclusion. Mark effects within the
  bound inconclusive.
- Fixture inputs are in the harness. It runs on a disposable loopback listener
  with an in-memory Run acknowledgement, with no live ledger or TLS handshake.

## Run

```sh
cargo test --locked -p azami-client connect_latency -- --ignored --nocapture
```

The harness prints a CSV row per sample. Retain the unfiltered samples, including
outliers.

## Observations

The run on 2026-12-08 used Rust 1.100.1 on x86-64 Linux 7.3.6-3-cachyos
with an AMD Ryzen 9 9955HX. All 32 logical CPUs were available, with no
CPU quota on the test process's cgroup and no CPU pinning. The shared
host's one-minute load average was 85.85 near the start of the command
and 63.49 after collection. Background activity was uncontrolled.
The run used five untimed warm-up pairs before each operation in each
series. The command completed in 17.73 seconds after compilation.

[Raw samples](connect-latency-samples.csv) contain all 1,200 timed
observations. Arm 0 is the direct stub in both series. Arm 1 is the
direct stub in A/A and the shared client in A/B. The fixture and
measurement code are in [the latency test](../../../packages/client/src/tests/latency.rs).
The harness source at `ab9c76c1` has SHA-256
`89da34910db735ac71cf16249e5f1545862a5f3123237138c937230d2726fa87`.
The tracked raw sample CSV has SHA-256
`ab84bc1d0eaee0b7131fc4cc58fc65dc6203b45d9281b8c5a73da164b558ac58`.
All samples passed the reply equality and request-count gates. Cold
samples made one handshake. Warm samples made one handshake and one
Run start with one simulated commit. Recovery samples made two
handshakes and two identical Run starts with one simulated commit.

The latency columns show p50 / p95 / p99 in milliseconds. The paired
median is calculated from arm 1 minus arm 0 for each pair. The p95
increase is the arm 1 p95 minus the arm 0 p95.

| Operation | Series | Arm 0 (ms) | Arm 1 (ms) | p95 absolute paired difference (ms) | Paired median (ms) | p95 increase (ms) |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Cold | A/A | 1.150 / 4.079 / 5.303 | 1.107 / 3.892 / 4.953 | 2.447 | +0.013 | -0.187 |
| Cold | A/B | 1.099 / 1.923 / 4.389 | 1.098 / 1.735 / 3.566 | 0.705 | +0.012 | -0.189 |
| Warm | A/A | 1.699 / 3.262 / 5.196 | 1.574 / 2.813 / 3.927 | 1.524 | -0.076 | -0.448 |
| Warm | A/B | 1.492 / 3.238 / 3.936 | 1.491 / 3.849 / 6.925 | 2.199 | +0.036 | +0.611 |
| Recovery | A/A | 38.109 / 53.966 / 74.865 | 37.583 / 46.483 / 49.181 | 14.041 | -1.050 | -7.482 |
| Recovery | A/B | 36.302 / 53.037 / 55.741 | 36.497 / 54.918 / 58.743 | 17.738 | -0.500 | +1.882 |

## Outcome

The paired median and p95 increase for every operation fell within its
A/A noise bound. The effect on those metrics is inconclusive under
this load. Warm p99 was higher for the shared client in this series
(6.925 ms versus 3.936 ms); with 100 samples per arm and uncontrolled
background load, this run does not establish a repeatable tail effect.
Keep the outliers in the record. No adoption decision follows from
this result. Optimized builds, TLS, and production ledger latency
remain unmeasured.

## Trial record

| Method and outcome | Target | Baseline and candidate | Machine conditions | Results | Reason | Machine dependence | Originals (SHA-256) | Revisit conditions |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 2026-12-08 · Direct stubs vs. shared client over a loopback fixture · **On hold** | `packages/client/src/tests/latency.rs:105` at the measured harness revision | Client baseline `9cd83c0`. Both arms use harness commit `ab9c76c1`. No separate product candidate. | Linux x86-64, Ryzen 9 9955HX, 32 logical CPUs, no process CPU quota or affinity. Shared load 85.85 → 63.49 (one minute). VM status not recorded. | 100 A/A and 100 A/B pairs per operation. Cold, warm, recovery in order: A/A absolute paired p95 2.447 / 1.524 / 14.041 ms. A/B paired medians +0.012 / +0.036 / −0.500 ms and p95 increases −0.189 / +0.611 / +1.882 ms. | Median and p95 effects were within A/A variation. The higher warm p99 was descriptive. TLS and live Ledger latency were not measured. | Undetermined. Background load varied, and the comparison used a single debug host. | [Sample CSV](connect-latency-samples.csv) `ab84bc1d0eaee0b7131fc4cc58fc65dc6203b45d9281b8c5a73da164b558ac58`. Harness source `89da34910db735ac71cf16249e5f1545862a5f3123237138c937230d2726fa87`. | Repeat the same three operations with the fixed fixture, equal replies and request counts, and controlled load. Use paired median and p95 against the preregistered A/A p95 and require a repeatable excess before attributing a regression. Measure release builds, TLS, and a live Ledger separately. |
