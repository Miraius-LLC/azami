+++
[[trials]]
date = "Unknown"
topic = "cli"
trial_kind = "instructions"
title = "First stage 1 warm-up"
status = "Stopped"
reason = "Different executable filenames changed the clap usage text."
anchor = "trial-stage-1-warm-up"
revisit_when = "Give both binaries the filename `azami` in separate directories, and repeat the same help/version inputs. Require byte-identical output and exit before timing. The recorded retrial used this condition."

[[trials]]
date = "2026-12-11"
topic = "cli"
trial_kind = "instructions"
title = "Return help and version before Tokio startup"
status = "Adopted"
reason = "All presentation cases cleared 5% and their A/A p95, other cases stayed within the regression gate, and output and exits matched."
anchor = "trial-help-and-version"

[[trials]]
date = "2026-12-11"
topic = "cli"
trial_kind = "instructions"
title = "One Tokio worker for short-lived commands"
status = "Adopted"
reason = "Both targeted cases cleared their instruction gates with matched outputs and exits. Server and Worker retained their default runtime settings."
anchor = "trial-single-worker"

[[trials]]
date = "2026-12-11"
topic = "cli"
trial_kind = "latency"
title = "Renewed-control and second-pass loopback CLI survey"
status = "On hold"
reason = "The load bands differ and the optimized executable chooses its own runtime. This survey retains observations without attributing a wall-time change."
anchor = "trial-renewed-loopback"
revisit_when = "Repeat fixed CLI inputs with matched load and verified periodic renewals. For config explain and picker, hold outputs and ordering constant and isolate each path before choosing a candidate. No numeric cutoff for these follow-ups was recorded."

[[trials]]
date = "Unknown"
topic = "cli"
trial_kind = "diagnosis"
title = "Apple Silicon first-output diagnosis"
status = "On hold"
reason = "Whole Member-path gap identifies where to investigate. Stacks cannot isolate waiting or attribute a wall-time saving."
anchor = "trial-apple-silicon-profile"
revisit_when = "Use the same two-pane fixture and fixed output with separate measurements for observation, credential exchange, negotiation, and read. Revisit only for a reproducible first-output wall-time effect with the same verification behavior. No numeric cutoff was recorded."

[[trials]]
date = "Unknown"
topic = "cli"
trial_kind = "diagnosis"
title = "Shared Linux first-output diagnosis"
status = "On hold"
reason = "The profiled cost and the elapsed-time gap have different boundaries. The fixture does not isolate a removable cost."
anchor = "trial-linux-profile"
revisit_when = "Repeat the fixed CLI and two-pane fixture under matched load with separate wall and CPU measures. Isolate Member exchange or clap/Fluent construction and require a reproducible first-output effect with unchanged output and verification. No numeric cutoff was recorded."
+++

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

## Release latency survey, second pass

The survey measures the complete CLI entry point at `f8db144`.
It uses the first survey's Formation and two-seat Worker observation
fixture, a disposable SQLite file on tmpfs, a loopback HTTP server
with four Tokio worker threads, and a transparent timing proxy.
No native terminal delivery or TLS runs in this fixture. Both
executables use locked release builds with warmed page caches.

Run one CLI invocation at a time. Each fixed command has 100
pairs per A/A and A/B series after five warm-up pairs. A/B retains
the original `TOKIO_WORKER_THREADS=1` setting for arm B. The
optimized executable selects its short-lived runtime itself, so
this setting does not isolate a runtime change at `f8db144`.
Use the default arm for the survey of each command. The 100
distinct Assignment creations grow the same Run in sequence.
The separate picker measurement issues 100 requests after that
growth, including a fresh connection and the complete response.

Measure from process launch to the first captured output byte.
Measure HTTP time from the first request bytes to the first
response bytes at the proxy. Sum each invocation's HTTP round
trips before calculating percentiles. Each interval has its own
distribution. The pre-HTTP interval also includes connection
preparation and local work such as configuration resolution.

The first survey's Worker lease was not renewed. To compare
revisions with the same lease behavior, rerun `3e0e7ef` as the
control in the same queue slot as `f8db144`. The corrected
harness records both sides of the successful Worker handshake,
waits for the first periodic heartbeat before sampling, and
records the timestamp and success count of every renewal. The
handshake times bracket the lease's initial establishment from
the client perspective. Heartbeat traffic is counted separately
from CLI request and response samples.

### Observed response times

Both runs completed on the same AMD Ryzen 9 9955HX with 32 logical
CPUs, Linux 7.3.6-3-cachyos, Rust 1.100.1, and Python 3.15.3. The
Formation and observation digests matched. Each run recorded 3,300
CLI invocations. The renewed control recorded 7,300 HTTP round trips
and the second pass recorded 8,100, all with HTTP 200. The
800 additional round trips are the two requests per `run panes`
invocation in the four measured arms. The direct picker reads
are separate from these counts.

| Revision | Handshake request → success (UTC, 2026-12-10) | First periodic renewal, UTC | Sample start, UTC | Successful renewals |
| --- | --- | --- | --- | ---: |
| `3e0e7ef` renewed control | 18:04:51.784 → 18:04:51.795 | 18:04:59.832 | 18:04:59.832 | 18 total, 17 periodic |
| `f8db144` | 18:07:15.116 → 18:07:15.119 | 18:07:23.138 | 18:07:23.139 | 8 total, 7 periodic |

The lease timeout was 60 seconds. Each run had a successful initial
renewal and one successful periodic renewal before sampling. The
periodic interval was eight seconds.

Measurements below are p50 / p95 / p99 in milliseconds with
100 invocations per row at `f8db144`. The fixed commands use
the default A/B arm. The final row is the separate API workload.

| Operation | First output | Before first HTTP request | Summed HTTP round trips |
| --- | ---: | ---: | ---: |
| `--help` | 3.272 / 7.197 / 8.144 | — | 0 requests |
| `--version` | 3.029 / 6.176 / 9.156 | — | 0 requests |
| `config explain` | 3.674 / 8.173 / 11.850 | — | 0 requests |
| Operator `status` | 9.853 / 14.974 / 17.800 | 6.298 / 9.007 / 11.149 | 1.878 / 4.081 / 7.794 |
| Member `status` | 15.804 / 32.663 / 51.275 | 5.904 / 11.261 / 22.390 | 5.898 / 12.148 / 20.954 |
| `run panes` | 6.741 / 12.047 / 18.858 | 4.884 / 7.497 / 11.303 | 0.729 / 1.724 / 2.832 |
| `assign`, replay | 17.936 / 28.754 / 35.066 | 6.064 / 8.905 / 10.321 | 7.256 / 12.898 / 15.875 |
| `assign`, new | 32.790 / 79.913 / 98.438 | 4.881 / 14.763 / 22.713 | 23.474 / 41.734 / 62.859 |
| Member `inbox` | 21.595 / 34.207 / 41.088 | 6.894 / 10.176 / 12.245 | 8.587 / 15.500 / 22.371 |
| Picker API with a selected Run | — | — | 6.467 / 9.168 / 9.488 (includes connection and full response) |

The fixed workloads preserved output bytes and exits within each
run. Across revisions the exit status and the ordered RPC sequence
matched for every CLI workload except `run panes`. The old command
returned exit 2 without HTTP. The current command returned exit 0
after Handshake and ReadPickerView. The command now reads the pane
inventory without selecting a Run. The separate picker workload
selects the grown Run and also returns seating.

The one-minute load bands for the displayed control operations
were 68.60–87.48, and those for the second pass were 46.68–56.03.
No displayed operation had overlapping load bands across runs.
The earlier historical run also lacks successful periodic
renewals. These conditions leave no like-for-like elapsed-time
comparison with the first pass.

### Follow-up candidates

- Measure the pure local `config explain` path before considering
  a synchronous dispatch. Its first output median was 3.674 ms
  and it made no HTTP requests. Preserve resolution precedence,
  redaction, language, output bytes, and exit status.
- Measure pane inventory at larger Node and pane counts. The new
  `run panes` request's ReadPickerView RTT was 0.302 ms at the
  median with two panes, so the small fixture does not establish
  a need for optimization. Preserve pane IDs, labels, freshness,
  binding revisions, and ordering when evaluating any change.

### Second-pass checksums

| Evidence | SHA-256 |
| --- | --- |
| Renewed control CLI samples | `066274137eb46b34c2b8593c0a04082606fd0f6619eb8ec2934001cd4679bb80` |
| Renewed control HTTP samples | `d2b5b3b717f23c067ee241f3b143bfef656814d5ff19cf83b10b6920a0b503a5` |
| Renewed control heartbeat log | `f9e3275cec6564d2dc113ac1ab731554deb2d7eaf4080afca1a4814b927cc633` |
| Second-pass executable | `a67b69afefa047545e4d7ee890dae89e577b0017db4a5df6de43cb3701c8c800` |
| Second-pass CLI samples | `9fa0661214178127d9c11a839df8bc125b3b49b679169c21e6c1de27940bb6bf` |
| Second-pass HTTP samples | `76b77e29d7ddadaee2ad1146b7d984f5157dea60f811989fa43dbe68de87c90a` |
| Second-pass heartbeat log | `9b8c8db61d2faa1b21b739405b7becfb2319bbd9bc00287b628bdb4bb7001919` |
| Second-pass direct picker timings | `16fd967e5d7ebc4129299a6e8205d01d1f861bacd42617b1a638794507699418` |

## Apple Silicon first-output profile

This survey identifies where the first response spends time and which
paths merit a controlled timing experiment. It compares observations on
two hosts using one revision. Adoption requires a separate experiment
that isolates a change and demonstrates a wall-time effect while
preserving output, exit status, and verification behavior.

At revision `e3ef7044d91c5dbfff70cd7714772f446d557743`, build `azami` with
`cargo build --locked --release -p azami`. Use a fresh CLI process for
each invocation with warmed executable pages. Measure wall time from
process launch to the first byte read from stdout. Use English help and
version, and JSON for the three Formation reads.

The fixture uses a local Server backed by disposable SQLite, an enrolled
Worker, a Unix socket that serves a fixed two-pane Herdr observation,
two seats, and one open Assignment. The three Formation reads must
exit successfully. Keep the fixture credentials and raw captures private.
Run the five cases serially and verify the output bytes against each
case's initial invocation. Discard five warm-up invocations and retain
100 unprofiled timings per case. In a separate pass, use samply 0.13.1
at 2,000 Hz with 200 fresh invocations per case. The profiler samples the
CLI processes, so elapsed time waiting on the Server, Worker, or Unix
socket cannot be attributed from those stacks alone. The fixture uses
loopback HTTP without TLS or native terminal delivery.

The fixture runner starts an isolated Server, pairs and starts a Worker,
serves a fixed Herdr snapshot at a private Unix socket, and seats
`leader` and `reviewer` in one Run. It creates one Assignment for
`reviewer` before sampling. The disposable Server configuration, socket,
and credentials are generated by the runner. The pane/session IDs and
Assignment content are fixed. Port numbers and credentials vary per
run. With the fixture active and English selected, the command arguments
are:

| Case | Arguments |
| --- | --- |
| Help | `--help` |
| Version | `--version` |
| Operator status | `--json status --run run:profile` |
| Member status | `--json status --run run:profile --as-member reviewer` |
| Member inbox | `--json inbox --run run:profile --as-member reviewer` |

The Operator command uses the fixture's Operator token. The Member reads
use the reviewer pane ID, private socket, and enrolled Worker state.

The run used macOS 27.2.1 on Apple M5 Pro (arm64, 18 logical CPUs),
Rust 1.100.1, and samply 0.13.1. The timed run took 14 seconds. Other
scheduled work on the machine was paused. Both hosts used the default
CPU scheduling, with no affinity set by the fixture runner. The 1-, 5-, and 15-minute load averages were
4.74 / 8.69 / 7.57 at the start and 4.15 / 8.36 / 7.47 at the end.

| Command | First output p50 / p95 / p99 (ms) | Main-thread stack samples (including the first sample of each process) |
| --- | ---: | ---: |
| `--help` | 3.817 / 4.156 / 4.378 | 0 |
| `--version` | 3.793 / 4.185 / 4.879 | 0 |
| Operator `status` | 4.511 / 5.056 / 5.305 | 204 |
| Member `status` | 5.988 / 6.295 / 6.373 | 673 |
| Member `inbox` | 5.988 / 6.252 / 6.604 | 692 |

The capture retained 197 help process records and 200 version process
records, but neither capture contained a stack. Operator status had
only four main-thread stack samples after the first sample of each
process was excluded. These three profiles cannot rank startup frames.
The Member captures retained 473 and 492 subsequent main-thread samples
respectively. They show CLI runtime dispatch, HTTP client construction,
and RPC work. Worker-thread stacks frequently stopped in `kevent`;
use the unprofiled timings for end-to-end comparisons and treat those
stacks as evidence of polling, without assigning the whole interval
between samples to the polling call.

In the subsequent samples, the main thread was most often in a
condition-variable wait (283 of 473 Member status samples and 305 of 492
inbox samples). The runtime worker was most often in `kevent` (407 of
444 and 434 of 464 subsequent samples, respectively). The first CPU
delta includes time before the first observed frame. These figures
describe sample coverage and stack frequency. They do not measure the
elapsed time of an RPC or the amount of time saved by removing a frame.

### Follow-up candidates

1. **Member observation and credential exchange.** Member status and
   inbox both took about 1.48 ms longer at the median than Operator
   status. That gap gives the scale of the whole Member-specific path
   in this fixture. The Member path resolves the local session in
   `configured_member_client`, verifies the binding during credential
   exchange, negotiates with the Server, and performs the requested read.
   Separate these intervals before estimating savings. Reducing redundant
   connection setup might recover part of the gap. Removing or weakening
   binding verification would change the security contract. Measuring the
   intervals is low effort. Changing the exchange or connection lifecycle
   is a higher-effort change and requires stale-binding regression tests.
2. **HTTP transport construction.** Client construction includes building
   the Rustls root store even for the fixture's plain HTTP connection.
   Rustls frames appeared in the Member captures. The current data cannot
   isolate their wall-time cost. A small isolated timing probe can test
   plain HTTP transport construction separately, followed by a targeted
   change if it has a measurable effect. Any change must preserve HTTPS,
   origin validation, and redirect behavior.
3. **Help and version parsing.** Their first-output medians differed by
   only 0.024 ms. The stack captures cannot establish an optimization
   opportunity on macOS. The CLI already returns synchronously for these
   commands. A dedicated timing probe for clap construction and help
   localization would be low effort. Changing argument dispatch would
   require checking help output, localization, and failure semantics.

### Shared Linux comparison

Run the same fixture at `e3ef704` in a shared check queue slot on an AMD
Ryzen 9 9955HX (x86-64, 32 logical CPUs) with Linux 7.3.6-3-cachyos,
Rust 1.100.1, and perf 7.3.7-1. The release build settings, warm-up count,
sample count, and output checks match the macOS run. The Linux launcher
did not pin CPU affinity. The Linux measurement took 25 seconds after queue admission.
The 1-, 5-, and 15-minute load averages were 68.27 / 66.90 / 74.19 at
the start and 56.08 / 64.33 / 73.16 at the end.

For the separate profile pass, use `perf record -e cpu-clock:u -F 1999
--call-graph dwarf,4096` over 200 fresh invocations per command. Count
samples attributed to the CLI processes, including their loader frames
and excluding the launcher shell.
Divide the sum of the sample periods by 200 to express observed user
CPU time per invocation. This pass does not sample off-CPU waiting
or kernel execution.

| Command | First output p50 / p95 / p99 (ms) | CLI `perf` samples | Sampled user CPU per invocation (ms) |
| --- | ---: | ---: | ---: |
| `--help` | 3.202 / 5.601 / 8.404 | 506 | 1.27 |
| `--version` | 4.865 / 8.170 / 10.522 | 530 | 1.33 |
| Operator `status` | 8.771 / 20.981 / 28.597 | 696 | 1.74 |
| Member `status` | 15.229 / 28.215 / 30.698 | 904 | 2.26 |
| Member `inbox` | 13.197 / 20.172 / 26.503 | 1,052 | 2.63 |

The Linux loader accounted for 0.57–0.66 ms of sampled leaf user CPU
time per invocation across the five cases. The profiler resolved the
loader module, but most of its leaf symbols were unavailable. On Linux,
the local commands also show clap command construction and Fluent
localization. The inclusive `azami_cli::help::localize` samples
correspond to about 0.06 ms of observed user CPU time per invocation
for help and 0.07 ms for version. These are useful scales for a targeted
experiment, given the incomplete unwinding, and are not predicted
wall-time savings. Loader work is a larger observed cost on Linux.
Changing linkage would carry a higher build and distribution cost and
the current capture does not locate a specific removable loader cost.

Linux Member status and inbox had median first-output gaps of 6.46 ms
and 4.43 ms from Operator status. Their higher cost than Operator
status is consistent with macOS. The fixture, host load, and sampling
boundaries constrain the comparison. The Linux timings were collected
on a busy shared machine and the macOS timings during a quiet period.
The measurements cannot isolate an operating system effect or compare
off-CPU time across the two profilers.

### Decision

Defer changes to the Member credential path and to clap and Fluent
startup. Retain their measurements for a future comparison. Next,
measure the cost of building the Rustls root store separately from
connecting, negotiating, and reading a response. Compare elapsed times
on the same fixture before considering an HTTP-only transport path
that skips root-store construction. Keep the HTTPS path and its
certificate verification behavior. Consider the change for v0.0.2 if
the timing shows a measurable benefit and the transport change remains
limited in scope. Otherwise, defer it.


### Evidence

The originals archive contains the fixture runner, per-invocation
elapsed times, raw samply and perf captures, symbol sidecars, and
run logs. It remains access-controlled because captures can contain
local paths. The public record gives the fixture and measurement
boundaries. Repeating the exact capture requires the restricted runner.
[Request access](../../README.md#raw-records-and-cleanup) using the originals
archive checksum below.

| Evidence | SHA-256 |
| --- | --- |
| Private originals archive | `6b0edc08d4ae26c875bc9eabe239b24a4eb9ea77529e0fd9d0921d84a9957480` |
| Fixture runner, identical on both hosts | `f5569e42ae40ed4e1d31652dbf44263b89aa05ddd1a2d6e4741bf1ac621870f1` |
| macOS release executable | `209e0d9488e113d96ddf03e60c52095db8badd34e5bc3994744f6219ad822ea4` |
| Linux release executable | `a267484fb922ef631a701aaa6aeae7e3bd61c3a85b0f75127bc718fe5cd39ca4` |

## Trial record

| Method and outcome | Target | Baseline and candidate | Machine conditions | Results | Reason | Machine dependence | Originals (SHA-256) | Revisit conditions |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| <a id="trial-stage-1-warm-up"></a> First stage 1 warm-up · **Stopped** | `apps/azami/src/main.rs:27` at the baseline | `a1dede76` and a stage 1 build (standalone candidate commit not recorded). | No machine conditions recorded for the stopped warm-up separately. | Not measured. No timed pairs entered the result. | Different executable filenames changed the clap usage text. | Undetermined. | No original digest recorded for this warm-up. | Give both binaries the filename `azami` in separate directories, and repeat the same help/version inputs. Require byte-identical output and exit before timing. The recorded retrial used this condition. |
| <a id="trial-help-and-version"></a> 2026-12-11 · Return help and version before Tokio startup · **Adopted** | `apps/azami/src/main.rs:27` at the baseline, `:26–30` in the reviewed combined candidate | `a1dede76` → stage 1 build. Standalone stage 1 commit not recorded. Both stages were reviewed together at `710ec11` and their implementation landed at `c7f86d59`. | Linux x86-64, Ryzen 9 9955HX, eight logical CPUs in the affinity set, serial collection. Shared load 47.39 → 40.53 (one minute). Other load uncontrolled, VM status not recorded. | 30 A/A and 30 A/B pairs per case. Help/version A/A absolute instruction p95 0.18–0.44%. A/B paired reductions 8.70–9.39%. [Case-level results](#stage-1-results). | All presentation cases cleared 5% and their A/A p95, other cases stayed within the regression gate, and output and exits matched. | Undetermined across machines. Elapsed-time tails varied on the measured host. | Raw samples `d6493fa7b2e627aee2332ab4ec6311ca3b802787a08c788739ae43c5bb699135` | — |
| <a id="trial-single-worker"></a> 2026-12-11 · One Tokio worker for short-lived commands · **Adopted** | `apps/azami/src/main.rs:31–37` at the reviewed combined candidate | Stage 1 build → stage 2 build. Standalone stage commits not recorded. Combined review `710ec11`, landed implementation `c7f86d59`. | Same serial Linux host and eight-CPU affinity as stage 1. One-minute load 25.47 → 47.36. VM status not recorded. | 30 A/A and 30 A/B pairs per case. Config/status A/A absolute instruction p95 0.52%/0.15%, A/B paired reductions 5.45%/5.67%. [Case-level results](#stage-2-results). | Both targeted cases cleared their instruction gates with matched outputs and exits. Server and Worker retained their default runtime settings. | Undetermined across machines and live networks. Endpoint failure was local. | Raw samples `b8cf2497197c53e2df3fa773bff826aa072865449119225246b4c9633996fb49` | — |
| <a id="trial-renewed-loopback"></a> 2026-12-11 · Renewed-control and second-pass loopback CLI survey · **On hold** | `apps/azami/src/main.rs:27` at the renewed control and `:26` at the second pass | `3e0e7ef` control and `f8db144` second pass. No isolated runtime candidate. | Linux x86-64, Ryzen 9 9955HX, 32 logical CPUs, warmed page cache, shared slot, four Server workers. One-minute load 68.60–87.48 vs. 46.68–56.03. Affinity and VM status not recorded. | 100 pairs per fixed command per configured A/A and A/B series. Comparable cross-revision noise width and isolated A/B effect: Not measured. Second-pass medians include 3.674 ms for config explain and 0.302 ms ReadPickerView RTT. [Observed response times](#observed-response-times). | The load bands differ and the optimized executable chooses its own runtime. This survey retains observations without attributing a wall-time change. | Host load and lease behavior affected comparability. A portable effect was not established. | Renewed control CLI/HTTP `066274137eb46b34c2b8593c0a04082606fd0f6619eb8ec2934001cd4679bb80` / `d2b5b3b717f23c067ee241f3b143bfef656814d5ff19cf83b10b6920a0b503a5`. Second-pass CLI/HTTP `9fa0661214178127d9c11a839df8bc125b3b49b679169c21e6c1de27940bb6bf` / `76b77e29d7ddadaee2ad1146b7d984f5157dea60f811989fa43dbe68de87c90a`. | Repeat fixed CLI inputs with matched load and verified periodic renewals. For config explain and picker, hold outputs and ordering constant and isolate each path before choosing a candidate. No numeric cutoff for these follow-ups was recorded. |
| <a id="trial-apple-silicon-profile"></a> Apple Silicon first-output diagnosis · **On hold** | `apps/azami/src/main.rs:26` and `:267` at the profiled revision | `e3ef704` only. No separate product candidate. | Arm64 macOS 27.2.1, Apple M5 Pro, 18 logical CPUs, no affinity, scheduled work paused. One-minute load 4.74 → 4.15. VM status not recorded. | 100 unprofiled timings plus 200 separate samply launches per command. A/A pairs, A/A width and A/B: Not measured. Member status/inbox were about 1.48 ms slower than Operator status at p50. [Profile](#apple-silicon-first-output-profile). | Whole Member-path gap identifies where to investigate. Stacks cannot isolate waiting or attribute a wall-time saving. | Undetermined across hosts, schedulers and profilers. | Originals archive `6b0edc08d4ae26c875bc9eabe239b24a4eb9ea77529e0fd9d0921d84a9957480` | Use the same two-pane fixture and fixed output with separate measurements for observation, credential exchange, negotiation, and read. Revisit only for a reproducible first-output wall-time effect with the same verification behavior. No numeric cutoff was recorded. |
| <a id="trial-linux-profile"></a> Shared Linux first-output diagnosis · **On hold** | `apps/azami/src/main.rs:26` and `:267` at the profiled revision | `e3ef704` only. No separate product candidate. | Linux x86-64, Ryzen 9 9955HX, 32 logical CPUs, shared queue, no affinity. One-minute load 68.27 → 56.08. VM status not recorded. | 100 unprofiled timings plus 200 separate perf launches per command. A/A pairs, A/A width and A/B: Not measured. Member status/inbox p50 gaps 6.46/4.43 ms. Inclusive help/version localization sampled about 0.06/0.07 ms user CPU per invocation. [Profile](#shared-linux-comparison). | The profiled cost and the elapsed-time gap have different boundaries. The fixture does not isolate a removable cost. | Undetermined across hosts. The Linux and macOS load and profiling conditions differ. | Originals archive `6b0edc08d4ae26c875bc9eabe239b24a4eb9ea77529e0fd9d0921d84a9957480` | Repeat the fixed CLI and two-pane fixture under matched load with separate wall and CPU measures. Isolate Member exchange or clap/Fluent construction and require a reproducible first-output effect with unchanged output and verification. No numeric cutoff was recorded. |
