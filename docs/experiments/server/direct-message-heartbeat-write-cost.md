+++
[[trials]]
date = "2026-12-27"
topic = "server"
trial_kind = "io"
title = "Measure direct Message writes during a prolonged endpoint outage"
status = "Adopted"
reason = "Recorded 120 and 1200 committed writes in five minutes with one and ten pending destinations, using the existing Server claim and refusal paths."
anchor = "preregistration"

[[trials]]
date = "2026-12-27"
topic = "server"
trial_kind = "io"
title = "Measure the heartbeat recovery cutoff and concurrent Message input"
anchor = "five-minute-cutoff"
status = "Declined"
reason = "The cutoff stopped writes, but prevented recovery when only the recipient socket returned after five minutes."
revisit_when = "Compare a bounded recovery proposal on the same outage fixture and verify that socket-only recovery still works after five minutes."
+++

# Direct Message writes during a prolonged endpoint outage

## Preregistration

Count committed claim and refusal transactions and measure their wall time
while an eligible destination stays published but keeps refusing before
input. Use the existing five-second heartbeat for five minutes. Compare a
single pending Message with ten Messages for ten distinct destinations.
The timed windows begin after each Message has been refused twice. Require
unchanged observations and a final waiting status with the original refusal
reason. Report counts and descriptive transaction timings for each workload.

## Conditions

The baseline is `20c8cf402277bb5aa738860e8616f8af5cec751a` and the
candidate is `c7cdc1790af68dac2fdc027ea6baca9e3f205785`. The timed
workloads use the candidate only. There is no paired A/A sample or baseline
timing. The targets are `apps/server/src/workers/direct_delivery.rs:227`
and `packages/storage/src/ledger/messages/direct.rs:1150` and `:1826`.

Run one isolated SQLite database per workload on an Apple M5 Pro with 18
logical CPUs, macOS 27.3 arm64, Rust 1.100.1, and a debug test profile. The
two test fixtures run concurrently on the same machine. Other workloads
share the host. The Server receives real local Worker heartbeat RPCs and a
controlled Worker fixture returns definitive pre-input refusals. The fixture
does not run an agent, probe a real socket, or generate extra observations
after initialization.

Apply the [diagnostic patch](direct-message-heartbeat-write-cost-fixture.patch)
to the candidate. It instruments the existing writer transaction and
drives the one- and ten-recipient cohorts. Run it with
`cargo test --locked -p azami-server --lib stage2_heartbeat_load -- --nocapture --test-threads=2`.
The writer sample starts before acquisition and ends after successful
commit. It excludes dispatch reads, network, fixture pauses, and failed
or no-op claim attempts. The count is one sample per successfully committed claim or rejection,
regardless of SQL statement count or SQLite pages written.

## Results

| Pending Messages | Transaction | Count | Min (ms) | p50 (ms) | p95 (ms) | p99 (ms) | Max (ms) |
| ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | claim | 60 | 0.287 | 0.444 | 0.629 | 0.789 | 0.789 |
| 1 | refusal | 60 | 0.469 | 0.592 | 0.875 | 0.954 | 0.954 |
| 10 | claim | 600 | 0.156 | 0.251 | 0.694 | 0.886 | 4.849 |
| 10 | refusal | 600 | 0.336 | 0.492 | 0.747 | 1.050 | 6.115 |

The one-recipient window ran for 300004 ms and the
ten-recipient window ran for 300004 ms. All recipients
remained waiting with the original reason. Timing percentiles describe
individual writes within a single window per cohort. The
[sample journal](direct-message-heartbeat-write-cost-samples.csv)
contains each measured transaction.

The initial measurement fixture failed to compile because it matched the
wrong return type at the instrumentation boundary. It produced no sample.
The corrected fixture used the original workloads. The timings depend on
the machine and competing load. The recorded transaction counts describe
the exercised paths, rather than a throughput estimate for deployment.

Original SHA-256 digests:

- Successful journal: `b7b5b16e1b4626c08aee28801bb082252c6aaab80405b0123145cb6bdc97f573`.
- Diagnostic patch: `5cf7495c135299a1bdbb1173c425e9288cf7df85c783b74cbf1cc34f345eef37`.
- Preparation failure log: `57272e2cecdeb86d5dd16dd71366ecd11bcc30f4a7f120eaadffdc92ac825c4e`.

The full journal includes local build paths and is available from the
project maintainers by checksum. The checked-in sample
journal omits local paths and fixture identifiers.

## Decision

Use the existing Server heartbeat and normal claim for this recovery.
Keep the existing waiting status and refusal reason. A claim opens a new
input offer, so the previous refusal cannot stand in for the outcome of
that offer. The matching refusal must commit before the delivery becomes
eligible again. No change to this evidence rule was part of the trial.

## Revisit conditions

If a representative persistent outage puts measurable pressure on the
Ledger, compare write transaction counts and delivery recovery for the same
one- and ten-recipient workloads, then extend the setup to a retained
Ledger and measure foreground writer contention. This sample does not
establish a deployment throughput threshold.

<a id="five-minute-cutoff"></a>

## Five-minute cutoff and concurrent Message input

### Preregistration

Park ten different provider endpoints for five minutes. Hold the published
window and conversation identities fixed. Count committed claims and
outcomes for the ten original Messages and retain the outage beyond the
cutoff to check for further writes. Send one Message to the same healthy
window before parking the other endpoints and one near the scheduled
dispatch after a Worker heartbeat during the outage. Measure from the
public write invocation to the complete input in the healthy conversation.
One pair gives descriptive times without a baseline variation estimate.

### Conditions

The baseline is `094aded7ba2ff3359daabd8e8ed445275d2299f4`, and the
cutoff candidate is `5f09e64d9cc0185932828c975a1bbb0872eb2d12`.
The performance samples use the candidate with a diagnostic patch that
logs successful offer and outcome commits. The Server-only heartbeat code
under test is `apps/server/src/workers/registry/direct.rs:55` and
`apps/server/src/workers/registry/direct.rs:670`.

The run used one fresh SQLite Ledger and ordinary terminal PTYs with
Claude substitutes on an Apple M5 Pro, macOS 27.3 arm64, in a debug build
with Rust 1.100.1. The Worker used its real five-second heartbeat. A local
forwarding fixture retained the last published observations while passing
heartbeat and delivery traffic. The host remained shared with other workloads. Both latency measurements
used the same sender and healthy recipient. The loaded sample overlapped
a heartbeat dispatch for the ten parked windows.

### Results

| Workload | Measurement | Result |
| --- | --- | ---: |
| Ten parked Messages, first five minutes | Committed claims | 620 |
| Ten parked Messages, first five minutes | Committed refusals | 620 |
| Ten parked Messages, first five minutes | Total delivery write transactions | 1,240 |
| Ten parked Messages | Writes observed after the per-Message cutoff, allowing one second for in-flight commits | 0 |
| Healthy window, no parked Messages | Public write to complete input | 92.298 ms |
| Same window, ten parked Messages | Public write to complete input | 135.019 ms |

The write window lasted 300.003 seconds. All ten cutoffs elapsed while the
endpoints stayed parked for 322.001 seconds.
The ten Messages remained waiting with their refusal reasons. The successful
case is distinct from the invalid setup run, which omitted the observation
forwarder and sent failure notices for a different path. The startup run
was excluded before comparing timings.

The [per-recipient counts](direct-message-heartbeat-cutoff-samples.csv)
exclude bootstrap writes and the two healthy deliveries. Counts include the
initial claims and refusals for the ten parked Messages. The time difference
uses one pair on a shared machine, so its cause and repeatability are
undetermined.

Original SHA-256 digests:

- Successful Server and runner journal: `f3b57f0ed72a1f1bda4c0685f0362991441bc3f9ffdb6f45abde9d82f7765874`.
- Successful Worker journal: `d62b78ec97504cfcb8c2fedc3f4217a22b9c9d9b7f3342ff89128f51ca7ffbff`.
- Instrumentation patch: `fd3ea44334177b4e7390873e527cb2cb68f27da31d760fb4763dbab957586fda`.
- Excluded setup journal: `73f7910df5303b995de9e9b600eae87adda6979e35ce4f607fe8e4e9659d3359`.

Full originals contain internal local paths and are available from the
project maintainers by checksum.

### Decision

The original decision bounded heartbeat recovery from the first confirmed
refusal. That policy was withdrawn because the recipient socket can return
after five minutes without a new observation or Worker connection.
Ordinary Messages remain eligible on heartbeat until their body expires.
Closing notices retain their existing five-minute delivery deadline.

### Revisit conditions

If foreground Message latency needs qualification at release, repeat
matched idle and loaded pairs with the same provider, healthy window and
arrival point, establish A/A spread, and measure contention under a
representative Ledger. The single pair does not establish a regression
threshold.
