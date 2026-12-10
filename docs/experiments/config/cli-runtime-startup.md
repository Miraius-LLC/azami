# CLI runtime startup

## Preregistered protocol

Baseline: `a1dede76b255330c92c5432c5b1d938ba718af1c`. Build the locked,
optimized `azami` binary with the same toolchain and build profile for
every arm. Record executable and fixture digests. Assess changes in order:

1. Parse once and return help and version before constructing Tokio.
   Compare the baseline with this isolated change.
2. Compare the outcome of stage 1 with one Tokio worker thread for
   short-lived commands. Preserve the default multithreaded runtime
   for the Server and Worker entry points.

Use fixed English and Japanese invocations of help and version and a
fixed environment with no access to production credentials. Use
`config explain` and `status` with an unavailable loopback endpoint
as short-lived command workloads. The latter exercises connection
setup and a stable failure. Verify real Member and timeout behavior
separately with disposable integration fixtures.

For each stage and invocation, collect 30 A/A and 30 A/B pairs after
three warm-up pairs. Rotate A/A and A/B pairs within each round.
Alternate arm order and run samples serially. Record per-launch retired
user instructions with `perf stat -e instructions:u`. Measure elapsed
time separately from perf, from launch to process exit, and report
p50, p95, and p99. Record load, CPU affinity, versions, sample counts,
and all failures. Keep both arms on the same CPU set. Use a fixed
environment and warm file cache. Check stdout, stderr, and exit for
byte equality between arms, and verify the public JSON error code.

The primary criterion is a median paired instruction reduction of at
least 5% for each targeted case, greater than the A/A absolute pair
difference at p95, with no median instruction regression over 5% on
the other included cases. Report elapsed-time variation separately
and withhold any elapsed-time claim that exceeds the evidence. Stop a
comparison on a changed output or exit, an unavailable counter, or
excessive A/A instruction variation (over 5%). If a stage is
inconclusive, keep the previously verified behavior.

## Trial log

The first stage 1 trial stopped during warm-up. The executable copies
had different file names, which clap prints in the help usage line.
No timed samples from this trial were used. Both executables in the
next trial use the name `azami` in separate directories. The protocol,
inputs, thresholds, and output equality check are the same.

## Stage 1 results

The measurement ran serially with an affinity of eight logical CPUs
on an AMD Ryzen 9 9955HX with Linux 7.3.6-3-cachyos, Rust 1.100.1,
and perf 7.3.7. One-minute load was 47.39 at entry and 40.53 at
exit. Other machine load was uncontrolled. Elapsed times are
milliseconds and include full process exit. The table shows 30
pairs per case and series. A/A difference is the p95 of absolute
paired instruction differences relative to arm A. The elapsed-time
columns refer to A/B.

Reproduce with the recorded profile using
`cargo build --locked --release -p azami` for both arms. Run each
result as `azami` in a separate directory under the same affinity
and environment. Use `--lang en` and `--lang ja` before
`--help` and `--version`. Run `--lang en --json config explain`
and `--lang en --json status --run run:startup-fixture` with
empty home, configuration and data directories and
`AZAMI_SERVER_URL=http://127.0.0.1:1`. A fixture-only credential
satisfies the local configuration check.

| Command | A/A instruction difference p95 | A → B median instructions | Median paired reduction | A elapsed p50 / p95 / p99 | B elapsed p50 / p95 / p99 |
| --- | ---: | ---: | ---: | ---: | ---: |
| help-en | 0.18% | 2,733,640 → 2,492,795 | 8.81% | 6.284 / 10.664 / 19.862 | 5.129 / 10.218 / 15.065 |
| help-ja | 0.44% | 2,778,734 → 2,536,466 | 8.70% | 6.129 / 20.533 / 27.853 | 4.249 / 9.647 / 13.900 |
| version-en | 0.28% | 2,551,125 → 2,311,295 | 9.39% | 6.603 / 12.627 / 16.170 | 3.842 / 6.357 / 7.650 |
| version-ja | 0.29% | 2,578,194 → 2,337,440 | 9.33% | 5.850 / 17.334 / 24.466 | 3.912 / 6.827 / 9.019 |
| config | 0.44% | 2,669,057 → 2,627,948 | 1.48% | 7.006 / 21.141 / 31.331 | 6.150 / 12.728 / 13.506 |
| status | 0.14% | 2,730,438 → 2,700,605 | 1.09% | 34.361 / 44.431 / 73.340 | 34.385 / 58.499 / 67.434 |

Adopt synchronous help and version. All four presentation cases
cleared 5% and their own A/A p95. No other case regressed over 5%.
Standard output, standard error, and process exit status matched
for each case. The unavailable endpoint returned
`client_unavailable` in both arms. The load and tail variation
limit the elapsed-time interpretation.

## Stage 2 results

Compare the adopted stage 1 executable with the same code using a
Tokio multithreaded runtime with one worker for short-lived
commands. Server and Worker commands use Tokio's default worker
count. The runtime still enables the same I/O and time drivers.
The profile, machine, affinity, fixture and sample counts were
the same as in stage 1. The one-minute load was 25.47 at entry
and 47.36 at exit. Compare elapsed times only within this stage.

| Command | A/A instruction difference p95 | A → B median instructions | Median paired reduction | A elapsed p50 / p95 / p99 | B elapsed p50 / p95 / p99 |
| --- | ---: | ---: | ---: | ---: | ---: |
| help-en | 0.04% | 2,492,834 → 2,492,270 | 0.02% | 4.458 / 15.394 / 18.805 | 5.218 / 15.994 / 16.734 |
| help-ja | 0.06% | 2,536,430 → 2,536,246 | 0.01% | 4.703 / 19.391 / 20.350 | 4.183 / 12.505 / 15.751 |
| version-en | 0.05% | 2,311,448 → 2,310,888 | 0.02% | 4.415 / 16.074 / 27.521 | 5.204 / 20.140 / 31.342 |
| version-ja | 0.05% | 2,337,640 → 2,337,110 | 0.03% | 5.481 / 13.739 / 21.804 | 5.390 / 13.076 / 22.897 |
| config | 0.52% | 2,628,128 → 2,484,513 | 5.45% | 7.557 / 24.638 / 26.717 | 4.412 / 20.133 / 29.421 |
| status | 0.15% | 2,699,635 → 2,546,553 | 5.67% | 38.660 / 66.210 / 75.316 | 33.536 / 49.221 / 54.973 |

Adopt the one-worker runtime for short-lived commands. Both
targeted cases cleared 5% and their A/A p95 values. No other case
regressed over 5%. Standard output, standard error, and exit
status matched again, including the `client_unavailable` code.
The elapsed time measurements do not establish a production
latency reduction. The timing endpoint refuses a connection and
does not measure a successful network operation.

## Evidence checksums

| Input or output | SHA-256 |
| --- | --- |
| Preregistered protocol | `a1f12b6841e1bd8334c122ac9ce2961c88904315f365dcc88ef877177b0148b0` |
| Fixture description | `3505dc87c3279dcefde5139ab6c443d80df7634a6495a5087ed5e99835ac1890` |
| Baseline executable | `306dd8a41861bf8c6c9a2027220109e6c4df5d86f763bc362eb149bcba42cc1e` |
| Stage 1 executable | `a053418486a0cdd07c99808467e06f51232f4b03728e2ef1445283bbd6df8016` |
| Stage 1 raw samples | `d6493fa7b2e627aee2332ab4ec6311ca3b802787a08c788739ae43c5bb699135` |
| Stage 2 executable | `8e41b3eeba8514e9eb41211d4d7b7551a3489325e4e8648f16d098647ab59248` |
| Stage 2 raw samples | `b8cf2497197c53e2df3fa773bff826aa072865449119225246b4c9633996fb49` |
