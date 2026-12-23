+++
date = "2026-12-21"
topic = "worker"
trial_kind = "latency"
title = "Probe earlier after an established Worker connection drops"
status = "Adopted"
reason = "A bounded probe saved 103.0 ms paired median to the first fenced reoffer after short replacement."
anchor = "preregistration"
revisit = "Repeat the same replacement fixture and require a gain above 40 ms and baseline A/A variation with the same fenced recovery."
+++

## Preregistration

Compare release-survey candidates on the `56e92251` production source.
First check the installed supported Herdr snapshot shape using a
read-only request and publish only counts of panes with a terminal ID.
Compare native capture on the direct route with the documented
compatibility fallback. The route distinction is a diagnosis, not a
production change.

The implementation trial targets the Worker connection loop in
`apps/worker/src/connection.rs:483` and `:715`. After a connection has
successfully renewed its lease, try once at one third of the ordinary
first jittered delay. If the probe fails, keep the original first retry
deadline and the subsequent exponential backoff. Preserve initial
startup, new generation admission, observation reports, delivery fences
and Receipt recovery. Compare the same real Worker and replacement Server
fixture before and after. Do not send any synthetic work to real seats.

Use the Rust integration test
`cargo test --locked -p azami --test worker_receipts running_worker_resubscribes_after_server_replacement -- --exact --nocapture`.
An opt-in fixture marker measures process stop request to replacement
health, new subscription and first fenced reoffer of the same pending Task.
Wait for the original Worker to have an opportunity to renew its default
lease before taking the start timestamp. Measure the integrated workflow,
not just a timer. The outcome assertion retains the same Node and Task,
a new generation and a fenced offer, then exercises a Report and close.
Add an interrupted-stream control and a delayed restart to check that the
failed probe still permits recovery.

Use a native Apple Silicon shared development host, locked Rust debug
profile, warm binaries, loopback and a fresh SQLite Ledger per invocation.
No concurrent trials or builds by this experiment during sampling.
Record executable digests and observed host load. In addition to the
integration test's body and outcome assertions, record actual probe
counts separately from elapsed time.

Run one warm-up and three serial A/A pairs, then three A/B pairs in
AB, BA, AB order. Keep failed invocations and exclusions in the journal.
Stop the trial if safety checks fail. Adopt if the paired median
stop-to-reoffer improvement exceeds 40 ms and the largest baseline A/A
pair difference. Report nearest-rank p50, p95 and p99 descriptively.
Budget 12 minutes excluding builds.

### Bounded-probe follow-up

The first candidate consumes its ordinary timer only after an early
transport attempt returns. A slow dial can therefore occupy the original
deadline. Cap the early Handshake and subscription at that deadline.
Keep the first candidate's samples, including the delayed-start controls.
Repeat the same three A/B pairs and controls against the bounded candidate
using the same saved A and shared Server. Require the same adoption
threshold. Add a test where a renewed subscription drops, the early
Handshake stalls, and the ordinary attempt starts before the normal
three-second unary timeout.

At the bounded candidate warm-up, shared one-minute load was above 50,
compared with about 21 during the original A/A. Repeat one warm-up and
three A/A pairs after the bounded comparisons for a control near the new
load. For adoption, use the larger of the two observed A/A gaps and
retain all original pairs.

## Conditions

- Baseline production source `56e922512599fc5d9715748e6d8287893118c0f5`.
  Enable markers with `AZAMI_TEST_SAMPLE_RECONNECT=1`. Set
  `AZAMI_TEST_SAMPLE_RECONNECT_SERVER` to the same pre-change Server for both
  Workers. Build with `cargo test --locked -p azami --test worker_receipts
  --test shared_entry_compat --no-run` and use the two printed executables
  with `--exact TEST --nocapture`. Preserve the baseline test executable
  before compiling the candidate. The Worker runs as a library inside
  each test executable. The unchanged Server is a child with two Tokio threads.
- Before timing each replacement, leave 5.1 seconds for a heartbeat.
  The delayed control sets `AZAMI_TEST_HOLD_RECONNECT=1`, adding 350 ms
  after the old listener exits. Compare two A/B pairs, AB then BA. Use
  `running_worker_resubscribes_after_an_interrupted_subscription` for
  a separate A/B pair.
- The direct diagnosis uses `joined_worker_and_server_deliver_to_native_claude_and_codex`
  with one warm-up and three A/A pairs. Capture detects the full body in
  a 20 ms observation loop and is separate from a simulated start receipt.
- Apple Silicon host, 18 logical CPUs, 64 GiB, Darwin 27.3.0, Rust 1.100.1,
  5,000 ms heartbeat, 100–2,000 ms configured regular reconnect range, loopback,
  warm executables and disposable SQLite. Shared-system load was not controlled.
  Power-of-two attempt diagnostics are observations, not a full attempt count.
- Baseline Server SHA-256
  `f46a51e0a836676139598c30fd7c6a2e7d8314f23e0568727a0cc6fb44116092`.
  Baseline Worker test SHA-256
  `813538769c0bc843a0345a2d7f92fb3b9171b37dd1600172d085b0145efec3b4`.
  Baseline direct test SHA-256
  `a008bd125a0082ba0ca9825f336d22e3f724e6837dccb1904d360ad8714e8f01`.

## Results

### Compatibility route diagnosis

A counts-only read of the installed Herdr 0.9.5 session snapshot found
terminal IDs on all 84 panes, including all 82 panes with agent sessions.
In `plugins/herdr/src/observation.rs:1009` the Worker derives the stable
window from a valid socket namespace and a terminal ID. A missing window or
a peer lacking direct delivery can select legacy discovery
(`packages/storage/src/ledger/message_notices.rs:1038`). Its one-second scan
is at `apps/server/src/workers/registry/messages.rs:11`. The supported
installed shape exercised here has no missing terminal IDs. Keep the
compatibility scan and reservation rules for other hosts and older peers.


The direct-route repetitions produced a median of 48.1 ms to Claude native
capture (six samples, 41.2–53.5 ms) and 46.6 ms to the ordinary Codex queue
(six samples, 40.2–52.0 ms). p95 and p99 equal each group's maximum.
The two measurements start at the Member CLI invocation and end when the
simulated receiver has the full body. The Codex endpoint measures queue
entry. The existing test independently checks start receipts and one input
per Codex delivery in the regular, withheld-reply and dropped-queue arms.
The match with the survey's direct control explains the disagreement:
the 1-second fixture gap is the route choice, and the current Herdr shape
supplies the prerequisite for direct delivery.

### Candidate choice

The ordinary Report write sends the wake after commit at
`apps/server/src/run_commands.rs:1313`. The omitted-wake case intentionally
bypasses the Server. Closure notification can still become deliverable
during its wait. A confirmed prior non-submission in the direct path
can still be reclaimed (`packages/storage/src/ledger/messages/direct.rs:1021`).
No terminal fact establishing that the ordinary missing-notice case may
end sooner was reproduced. Faster Codex queue-absence classification risks
confusing slow pickup with failed input. The 30-pane Picker delay required
injected stalls of unrelated panes. The normal Server replacement
fixture repeatedly waits during a connection interruption, preserves the
pending Task, and permits a bounded probe without changing delivery authority.

### Baseline replacement A/A

Six valid samples, plus a passing warm-up. Stop-to-fenced-reoffer p50
180.9 ms, p95/p99 188.0 ms, range 154.7–188.0 ms. The three signed A/A
differences were 4.7, 31.2 and -22.7 ms. The recorded first waits were
103–170 ms. Stop-to-health p50 was 34.2 ms, and stop-to-subscription
p50 was 169.9 ms. The existing health probe polls, so the interval can
include time between actual readiness and its observation.

Candidate implementation `796ed4670`. Candidate Worker test SHA-256
`25225fde706c5ff9ed93aa1cc644882664c91ba0dd9d147836850981b7e90cf5`.

### First candidate A/B

The uncapped early probe cut stop-to-fenced-reoffer p50 from 221.4 to
88.6 ms in the three normal pairs, a median paired gain of 111.8 ms
(79.1, 139.0 and 111.8 ms). Baseline and candidate p95/p99 were 227.6
and 109.6 ms. The delayed controls gave 554.6/920.4 ms and 469.4/486.8 ms
(A/B). These two pairs establish recovery with a failed early transport
attempt, and do not establish a long-outage speedup. The first candidate
recovered the interrupted subscription in 61.1 ms versus 181.9 ms for A.
The follow-up caps in-flight probe work independently of those results:
without a cap a slow first RPC can consume work time beyond the original
regular retry deadline.

### Bounded candidate A/B

Final implementation `c83817eb2` on top of `796ed4670`. Its Worker
test SHA-256 is
`9c9746782724cd6982e7c88daea78907cfeeedf37db6ec00676823f9c207953d`.
The stalled-Handshake regression failed on the uncapped candidate at
the 2-second test deadline. With the cap it passed, and the ordinary
attempt started at the 100 ms configured deadline plus scheduler
delay. The test observes recovery of a renewed connection and uses a
3-second normal unary timeout. No changed peer gets local work from a
handshake or subscription that is canceled mid-probe.

| Interval from stop request | A p50 (ms) | B p50 (ms) | A p95 / p99 (ms) | B p95 / p99 (ms) |
| --- | ---: | ---: | ---: | ---: |
| Replacement health | 44.2 | 69.7 | 84.8 / 84.8 | 84.3 / 84.3 |
| Worker resubscribed | 185.9 | 88.2 | 211.1 / 211.1 | 106.9 / 106.9 |
| Same Task was reoffered with its fence | 209.1 | 102.5 | 222.1 / 222.1 | 119.1 / 119.1 |

Three serial AB, BA, AB pairs plus one candidate warm-up all passed.
The three stop-to-reoffer paired gains were 106.6, 103.0 and 85.1 ms,
with a median gain of 103.0 ms. Initial logged waits were 132–169 ms
for A and 44–63 ms for B. The p95 and p99 values describe the maximum
of each small arm. Earlier health observation does not account for
the gain, as B's median health observation occurred later.

The 350 ms delayed controls recovered in 544.4/535.5 ms and
579.7/442.2 ms (A/B). B's first two logged waits were 43+83 ms and
46+88 ms. The existing exponential schedule follows the second
attempt. These controls establish recovery after a failed probe under
a delayed restart, with too few samples to infer an effect in long outages.


The interrupted-subscription control recovered in 270.7 ms on A and
68.2 ms on B, a descriptive single pair. The additional A/A yielded
p50 183.5 ms, p95/p99 210.4 ms, and signed paired differences of
5.5, -24.4 and -15.4 ms. Its load fell to 30.62–32.80, between the
first A/A and the bounded A/B (54.12–56.91 for the three short pairs).
The larger A/A gap remains 31.2 ms. Compare the two arms within each
pair. Host-load differences across cohorts limit absolute comparisons.
The reported p50 uses the sample median, including the mean of the
middle two values for even cohorts. p95 and p99 use nearest rank.

Across the diagnosis and both candidate rounds, 47/47 fixture
invocations passed, including their warm-ups. The aggregate one-minute
load range was 20.82–56.91. The [raw marked samples](established-reconnect-first-probe.csv)
have SHA-256 `d96dbb8d8ed00fe4945fc3dc587fc3d7667e19ff2c2f38d741536cc095564990`.
Empty trailing CSV cells reflect marker fields that do not apply.
The fixtures released their disposable Servers and Ledger directories.

## Decision

Adopt the one bounded early probe for a renewed Worker connection.
The normal-replacement paired gain of 103.0 ms exceeds both 40 ms and
the largest A/A gap of 31.2 ms. The replacement fixture observed the
same Worker Node, a new generation and the same fenced Task Delivery,
then submitted the Report and closed the work. Faster attempts neither
authorize input nor replace observation or receipt checks. On failure
the probe yields to the ordinary retry at the original deadline.
The extra attempt is limited to an outage after a successful renewal.

The ability to recover earlier depends on readiness and transport
latency. The wall times are local SQLite and loopback fixture values.
For prolonged outages, the timing goal is the original regular retry
schedule. The data establish recovery, not a long-outage speedup.

## Revisit conditions

Repeat the same Worker replacement entry point under matched load and
a representative remote TLS deployment. Track time to the first fenced
reoffer, retry count and receipt recovery. Revisit the policy if the
median benefit falls below 40 ms or comparable A/A variation, or if
the additional probe affects regular retry deadlines or delivery evidence.
As the Worker fleet grows, measure admission wait and the total reconnect
attempts before diagnostic sampling during simultaneous disconnects.

The final `mise exec -- cargo xtask check` completed successfully.
OpenSpec validated 102 items and nextest passed 1,670 tests with 131
skipped. The earlier workspace check was stopped before completion to
apply the probe deadline correction.
