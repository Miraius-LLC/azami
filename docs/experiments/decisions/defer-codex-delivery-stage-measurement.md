+++
[[trials]]
date = "2026-12-12"
area = "Formation"
title = "Defer Codex Delivery stage measurement to v0.0.3"
status = "On hold"
experiment = "Compare the Ledger interval from session bind to Receipt Event and inspect the fixed revision's Codex queue and Receipt paths."
result = "The Codex comparison medians were 1,984 ms on PostgreSQL and 2,184 ms on SQLite. The successful Azami path has no fixed two-second wait. The measured interval does not establish which stage accounts for the delay."
reason = "Measure session observation, queueing, and Receipt handling separately in the v0.0.3 follow-up before choosing an optimization."
details = "[Release decision inputs](../formation/cross-machine-delivery-latency.md#release-decision-inputs) · [v0.0.3 measurement plan](../../roadmap/v0-0-3.md#measurements)"
topic = "formation"
trial_kind = "diagnosis"
revisit_when = "Use the fixed Codex Assignment and live route. Instrument session observation, admission, queue, turn start, hook and durable Receipt on matching monotonic boundaries. Run marker-on versus marker-off controls and record A/A; preserve one submission and one Receipt. Apply the native p95 budgets to the offer-to-adapter and dispatch-to-evidenced-turn-start boundaries only."
anchor = "trial-record"

[[trials]]
date = "2026-12-14"
area = "Formation"
title = "Preregister Codex Delivery timing by stage"
status = "On hold"
experiment = "Pair warm idle and controlled busy sessions separately. Measure visible prompt, queue acceptance, prompt hook and durable Receipt on defined clocks."
result = "Not measured. Zero warm-ups or paired samples. No new raw originals or SHA-256."
reason = "A logged-in disposable Codex session and a reviewed fixture are pending. Decide on production instrumentation after attribution and overhead checks."
revisit_when = "On the pinned disposable topology, run A/A and probe-off/on pairs through task create. Require matching Delivery evidence and uncertainty below the registered limits before attributing latency."
topic = "formation"
trial_kind = "latency"
anchor = "codex-stage-preregistration"
+++

## Trial record

This decision uses the [shared cross-machine trial record](../formation/cross-machine-delivery-latency.md#trial-records). It adds no samples. The source line numbers below refer to the measured revision.

| Method and decision | Target (file:line) | Baseline and candidate | Machine conditions | Results and comparison | Reason | Machine dependence | Original evidence (SHA-256) | Revisit conditions |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 12 Dec 2026 — Codex bind-to-Receipt timing and source diagnosis — **On hold** | `apps/worker/src/delivery.rs:1092` (native submission); `apps/cli/src/hook_settings.rs:199`; `apps/worker/src/connection.rs:745` (forwarding). | `6f3a6b49ba8d9b43fe8d27ab79057aaabe1c56d1` for both backends; diagnosis at that source revision. Candidate probe or optimization: Not measured. | One Linux amd64 VM with host-network TLS; warm Claude Code on Linux and Codex on arm64 macOS (18 logical CPUs, 64 GiB RAM). PostgreSQL 19 on a separate host, SQLite on local ext4. Per-block CPU assignment and load: No machine conditions recorded. | Same 20 A/A pairs per backend and 20 A/B pairs for Codex. Bind-to-Receipt A/A maximum absolute deltas: 6,247 ms PostgreSQL and 7,588 ms SQLite. A/B cohort medians: 1,984/2,184 ms. Per-stage A/A and instrumentation A/B: Not measured. | The successful path has no fixed two-second wait. The Ledger span does not isolate session observation, queue or agent time, hook execution, forwarding, or commit. | Yes for the observed live route; individual stage and machine effects are undetermined. | Final PostgreSQL extract `88916a0ab8f636c6c8e9b685bd160f0e2e469a080c094ba84fcbf468c44e8b3a` and SQLite extract `d489f2c158b25cc89ef30b23ec53184c88e927d0a4dcbb485d90a7f8e8938132`; see [extract coverage](../formation/cross-machine-delivery-latency.md#preserved-ledger-extracts). Complete per-trial archive SHA-256: Not measured. | Use the fixed Codex Assignment and live route. Instrument session observation, admission, queue, turn start, hook and durable Receipt on matching monotonic boundaries. Run marker-on versus marker-off controls and record A/A; preserve one submission and one Receipt. Apply the [native p95 budgets](../../../openspec/changes/archive/2026-12-28-measure-formation-workflow/tasks.md#2-measure-native-delivery) to the offer-to-adapter and dispatch-to-evidenced-turn-start boundaries only. |

<a id="codex-stage-preregistration"></a>

## Preregistration — 14 Dec 2026

**Question.** Determine where time accrues between Task creation and the
first visible prompt in a warm Codex pane. Test whether a busy turn increases
the queue-acceptance-to-prompt interval. Treat the previously reported 4–10 s
and waits of minutes as motivation with unknown sample counts. The primary
outcomes are milliseconds from create invocation to visible fixture prompt
and from enqueue acknowledgement to visible fixture prompt. Report a separate
create-to-durable-Receipt interval and a separate hook-start interval.
First model output is outside the visible-prompt metric.

**Target and revision.** Baseline source `fc1c309`. Before any warm-up, record
its full SHA and binary hashes, the fixture probe patch commit and hashes,
and the exact Codex, Herdr, OS and Rust versions. The candidate is the same
source plus the fixture-only probes below. Its revision and hashes are pending.
Start with one disposable macOS arm64 host and local SQLite. Pin build profile,
model/provider, warm cache state, host CPU and resource limits, private config,
approved hook definitions, topology and background load. Record machine
conditions at run start and deviations per sample. No separate backend or
host comparison is registered here. Stage results may depend on this topology.

**Fixture and entry point.** Use a logged-in, disposable Codex session with a
private Codex home, verified thread and trusted Receipt hook. This session is
currently unavailable. Use disposable Server, Ledger, Worker and Herdr with
one coordinator and one recipient, and one Delivery in flight. Prepare the
Run once per fixture and reset to the same state between samples. Record
fixture generation steps, exact synthetic input bytes, SHA-256 and the ordered
sample ID list before warm-ups. The coordinator invokes the normal CLI
(`apps/cli/src/formation.rs:797`, `apps/server/src/run_commands.rs:440`):

```sh
azami --json task create --run "$fixture_run" --as-member lead --member recipient \
  --summary "Reply with DELIVERY-TIMING-PROBE only." \
  --acceptance "Show the fixture prompt once and return DELIVERY-TIMING-PROBE." \
  --command-id "$sample_id"
```

In the idle cohort require a warm pane with no active turn. In the busy cohort
start a synthetic turn holding a preauthorized fixture tool. Require an
explicit tool-start signal and release the tool 30 s after create invocation
on the harness clock, independently of Delivery or Receipt. Record actual
tool release and prior-turn end separately. Exclude question and permission
waits from this cohort. Verify the prior turn still holds the tool at
invocation and ends without intervention. The busy condition tests controlled
backlog and does not estimate the prevalence of minute-long waits.

**Observation points.** Correlate with synthetic sample ID and Delivery ID in
private fixture evidence. Use the same screen observer in every arm. Timestamp
the first frame displaying the fixture prompt in the recipient pane. Capture
the first frame proving absence immediately before it and retain the interval
as observer uncertainty. Synchronize the frame clock to the harness with a
fixture marker at the start and end of each block. Keep ordinary CLI stdout,
exit status and error code. Collect committed Receipt evidence using the
existing status read after the observation window and record query visibility
separately from commit return.

| Boundary | Fixture evidence to add |
| --- | --- |
| Create and offer (`apps/server/src/run_commands.rs:462`, `apps/server/src/workers/registry.rs:391`) | Harness invocation/exit. Server request entry, Task transaction commit return and actual stream emission. Worker offer decode/handler entry. Record channel send separately if it precedes stream emission. |
| Worker preparation and queue invocation (`apps/worker/src/delivery.rs:837,1000,1247`) | Observe/snapshot begin and end, route selection, bind and admission RPC send/return, adapter invocation/return, queue child spawn and exit. Preserve its exit classification in fixture evidence. |
| Native enqueue and consumption | If the exact Codex version exposes a correlated acknowledgement or can be built for the fixture, mark acceptance at the native queue writer after successful insertion and mark removal at the consumer. Verify the same synthetic input and verified thread. A stock exit or spawned process alone does not establish enqueue. If native markers are unavailable, report enqueue/dequeue as `Not measured` and label spawn/exit-to-hook as a proxy that includes other work. Do not subtract overlapping intervals. |
| Hook and Receipt (`apps/azami/src/main.rs:81`, `apps/worker/src/connection.rs:766,831`, `apps/server/src/workers.rs:1169`) | Private hook wrapper stamps entry/exit around the existing handler, preserving arguments, stdin/stdout and exit behavior. Measure Worker socket intake and local durable-save acknowledgement, forward send/response, and Server Receipt transaction commit return. Join the matching hook and Receipt with the original Delivery. Keep prompt appearance, hook entry and Receipt commit as independently reported observations. |

The probes are confined to the fixture and can buffer monotonic marks in
memory and flush after each sample. Never put prompt bodies, tokens, private
paths or session identities in shared outputs. If a patched Codex is needed,
treat its marks as an additional probe arm and apply the same equivalence
and overhead checks against the pinned stock provider. Record any boundary
that remains inaccessible.

**Clocks and probe overhead.** Measure local spans in the same monotonic
domain. Across processes first verify a shared clock origin or bound each
process-to-harness offset with timestamp exchanges. Before and after each
block, take ten exchanges per domain, bracketing a remote timestamp between
local send and receive. Retain raw bounds, offset drift and frame uncertainty.
Propagate the bounds to each cross-domain interval. Use a single-host
observer to reduce clock uncertainty. Withhold numeric stage attribution
when combined alignment uncertainty exceeds 20 ms or can reverse the order
of candidate contributors. Keep same-domain spans and describe unresolved
cross-domain intervals. Screen sampling must resolve at least 60 frames/s
and report observed gaps. Use a passive external capture where available.
When capture runs on the test host, compare capture-off/on with identical
external Receipt endpoints before using it for attribution.

**Sampling and criteria.** One sample is one invocation and one matching
visible prompt and Receipt. Use two warm-ups per configuration/cohort,
20 same-baseline A/A pairs and then 20 baseline/probes-on A/B pairs per
cohort. Use alternating AB/BA order with one pair at a time. For an extra
capture or Codex probe arm use the same paired controls. Bound each sample
to 60 s (idle) or 90 s (busy) for observation and each cohort to four hours.
Stop the block for duplicate input, wrong session, changed command/normalized
result or missing authentication. Keep attempted, timed-out, interrupted,
and partial observations with reasons. Resume only under a dated amendment
or within the original registered conditions. Normalize only synthetic IDs,
timestamps and explicitly machine-local metadata in equivalence checks.

Use a probe arm for attribution only if visible and durable-Receipt
endpoints preserve behavior and their median absolute paired shifts are at
most 20 ms, their p95 absolute shifts at most 50 ms, and their median shifts
are within the observed A/A spread. For capture-off use the common Receipt
endpoint. Investigate unexplained A/A differences before interpreting A/B.
Report p50/p95/p99, sample counts and A/A spread by cohort and boundary.
At 20 pairs the tails are descriptive. Attribute a leading stage only when
its separation from alternatives exceeds probe and clock uncertainty and
ordinary variation. Use the existing provisional 250 ms offer-to-adapter and
2 s dispatch-to-evidenced-turn-start p95 budgets only for matching warm
idle boundaries (`openspec/changes/measure-formation-workflow/tasks.md:50–57`).

### Conditions

Planned as above. Actual machine conditions and artifact hashes are pending.
No operator service or user configuration was used for the preregistration.

### Results

Not measured. Attempted and completed samples: 0 and 0. There are no new
measurement originals or SHA-256 values. After execution retain the raw
event and calibration journals, frame timestamps/evidence, fixture inputs,
CLI and Receipt outputs and exclusion log. Keep publishable originals beside
the record or report their durable artifact path/link and SHA-256. For
restricted originals record access and artifact ID or checksum. Record
fixture-owned resource cleanup after preserving evidence.

### Decision

**On hold.** Authentication, fixture evidence and probe controls are pending.
Consider product instrumentation only after the stage findings and overhead
are recorded. Append the measured outcome, rationale, machine dependence
and decision in this record and regenerate the Formation and central indexes.

### Revisit conditions

Run the pinned create command in the two registered cohorts once the
disposable authenticated session and fixture are available. Confirm equivalent
submissions and Receipts, A/A spread, clock bounds and probe-overhead limits
before using the paired intervals to attribute a delay or revisit the decision.
