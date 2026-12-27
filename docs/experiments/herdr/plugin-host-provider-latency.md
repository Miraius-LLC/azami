+++
[[trials]]
date = "2026-12-08"
topic = "herdr"
trial_kind = "latency"
title = "Provider snapshot and fake guarded handoff baseline"
status = "On hold"
reason = "A fake peer provides a local reference only; it does not measure native input or Worker-to-server transfer."
anchor = "trial-snapshot-and-handoff"
revisit_when = "Run the same one-pane subscription or matching fake guard serially under controlled load. Preregister a smallest worthwhile delta for each boundary, collect A/A, and compare a candidate only if pane/acknowledgment checks still pass."

[[trials]]
date = "2026-12-08"
topic = "herdr"
trial_kind = "latency"
title = "Fixed Worker and provider reference fixtures"
status = "On hold"
reason = "The three boundaries use different fixtures and the earlier provider run had a different load. Neither adding them nor comparing the runs gives a measured improvement."
anchor = "trial-worker-provider-fixtures"
revisit_when = "Repeat each original fixture in isolation; establish its A/A spread and preregister a per-boundary threshold before A/B. For real provider and server behavior, measure separately under Worker latency tasks."
+++

# Plugin host provider latency

## Trial records

The integration cases below describe functional contracts. Only the timed fixtures contribute to these trial rows.

| Method and decision | Target (file:line) | Baseline and candidate | Machine conditions | Results and comparison | Reason | Machine dependence | Original evidence (SHA-256) | Revisit conditions |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| <a id="trial-snapshot-and-handoff"></a> 8 Dec 2026 — Provider snapshot and fake guarded handoff baseline — **On hold** | `plugins/herdr/src/observation.rs:381`; `plugins/herdr/src/worker.rs:192` at fixture revision. | `bd4cba36725d64d29015caad47b78c3f04f7e7e3` plus the measurement tests at `c5a358c`; provider implementation unchanged. No candidate benchmarked. | AMD Ryzen 9 9955HX, 32 logical CPUs, Linux 7.3.6 x86-64, rustc 1.100.1, release profile, no CPU isolation. One-minute load 74.63 at compilation, 70.08 after the run. | One run, 200 samples per case after 20 warm-ups. Snapshot p50/p95/p99 54.322/144.008/220.793 µs; fake handoff 0.110/0.121/0.141 µs. Identical-condition A/A and A/B pairs: Not measured. | A fake peer provides a local reference only; it does not measure native input or Worker-to-server transfer. | Yes for stated load, OS, local socket and in-process boundaries. Cross-machine variation is not measured. | Tested sources and SHA-256 in [Observations](#observations). Raw sample journal SHA-256: Not measured. | Run the same one-pane subscription or matching fake guard serially under controlled load. Preregister a smallest worthwhile delta for each boundary, collect A/A, and compare a candidate only if pane/acknowledgment checks still pass. |
| <a id="trial-worker-provider-fixtures"></a> 8 Dec 2026 — Fixed Worker and provider reference fixtures — **On hold** | `apps/worker/tests/observations.rs:155`; `plugins/herdr/src/observation.rs:381`; `plugins/herdr/src/worker.rs:192` at fixture revision. | `af5fc302062f7eae92f69e16f44b610f4e40803b` plus the Worker test; fixture entry points at `d672c16`. No candidate benchmarked. | AMD Ryzen 9 9955HX, 32 logical CPUs, Linux 7.3.6 x86-64, rustc 1.100.1, release profile, no CPU isolation. One-minute load 30.28 before and 30.91 after. | One run, 200 samples per case after 20 warm-ups. Worker view p50/p95/p99 0.181/0.220/1.172 µs; provider snapshot 34.175/103.754/130.004 µs; fake handoff 0.110/0.150/0.170 µs. Identical-condition A/A and A/B pairs: Not measured. | The three boundaries use different fixtures and the earlier provider run had a different load. Neither adding them nor comparing the runs gives a measured improvement. | Yes for this shared-host timing; controlled variation is not measured. | Worker fixture SHA-256 `a81f793762cc0f1812f184d9b00799218c0413fe3f2b30ac8844a670042989f9`; three provider source digests in [Observations](#observations). Raw sample journal SHA-256: Not measured. | Repeat each original fixture in isolation; establish its A/A spread and preregister a per-boundary threshold before A/B. For real provider and server behavior, measure separately under [Worker latency tasks](../../../openspec/changes/archive/2026-12-28-measure-formation-workflow/tasks.md#3-measure-worker-connections-and-projections). |

## Questions and conditions

The historical runs recorded the elapsed latency of the bundled Herdr provider's initial
snapshot and the local guarded submission contract as reference values.
The snapshot fixture starts an explicit subscription and reads one pane
from a separate Unix socket connection. The submission fixture presents a
matching session to an in-process fake guard with one acknowledged text
handoff. No real pane receives input.

Use the release profile and a single Tokio test thread. Take 20 warm-up
iterations and retain 200 samples per case. Report p50, p95, and p99 in
microseconds using nearest rank. Exclude listener setup and fake guard construction from the timed
interval. The snapshot interval includes the fake socket peer's responses. Check the returned pane or confirmed
handoff on every iteration. Stop on an incorrect result or a hung fixture.
The two cases exercise different paths, so their values do not form a
before-and-after comparison or set a release threshold.

The snapshot boundary ends when the provider returns its populated
snapshot. The submission boundary ends when the provider returns the
fake host's result. Worker-to-server transfer, server projection, picker
refresh, and native Herdr guarded submission require separate workloads.

## Reproduce the snapshot measurement

```sh
cargo test --locked --release -p azami-plugin-herdr measure_provider_snapshot -- --ignored --nocapture --test-threads=1
```

The snapshot uses a single pane `w1:p1` named `fixture`. The historical
submission fixture remains reproducible at `c5a358c` with the same command
and the filter `measure_provider_guarded_submission`. The bundled host
reports submission as unavailable while the deadline is still open and
reports a definitive non-submission when the deadline has expired.

## Integration cases

Source inspection on the baseline confirms that the Worker takes the
ordered routes from `AgentDefinition` and takes the provider deadline and
Herdr eligibility from `azami-config`. The Worker returns typed dispositions
for the delivery layer and maintains a current pane view for one provider
subscription. It drops that view when continuity is lost. The server
projection owns the connection generation that fences observation reports.
The shared client exposes connection primitives and failure types, and
the localization crate exposes the message catalog API. No client method
reads the Worker observation projection yet, and the typed deferral has
no live coordinator notification path. The cases below give the acceptance
boundaries for the dependent changes.

- **AgentDefinition and shared configuration.** Pass the resolved delivery
  deadline into provider settings. Preserve declaration order for native
  routes. Apply the server's resolved deployment policy before trying
  Herdr. An unavailable route guarantees no input and permits the next
  declared route. A definitive non-submission also permits the next route
  while the deadline remains. On expiry, defer the Delivery. When input
  may have been submitted, reconcile the original attempt.
- **Observation and the shared client.** Feed a provider snapshot into the
  Worker view. Invalidate it on a gap and reopen from a fresh snapshot.
  When the server projection and picker are available, exercise reading a
  binding through the client, replacing that session, and rejecting the old
  seating confirmation without changing seats. Refresh and require a new
  confirmation.
- **Localization and Delivery.** Keep the provider and Worker outcomes
  typed. The consuming delivery path presents the visible deferral and
  coordinator notice through the localization API. Verify the same
  deferral reason in both views for a host without the guard. A confirmed
  handoff is evidence of input admission. An uncertain result requires
  reconciliation of the original attempt.
- **Guard enforcement.** The historical fake host exercised a guarded handoff
  and a session replacement at the input boundary. The native success case
  requires a Herdr host with a documented expected-session precondition.

## Observations

The baseline is `bd4cba36725d64d29015caad47b78c3f04f7e7e3` plus
the measurement tests in this change. The provider implementation was
unchanged. The SHA-256 digests of the tested source files are
`bcd0d699d677afdd169e5fb0528a251b51fd4a2379b20c5fe9c7f046fc541a39`
for `lib.rs`,
`cfd0145c39faa61438afc29082d492183f9521bf48d1a702fb4b3c2400419843`
for `observation.rs`, and
`3a05a3bae079e3674e2f6c2595d21e70bb83910158272739950bb125401fe622`
for `worker.rs`.

The machine used an AMD Ryzen 9 9955HX with 32 logical CPUs, Linux
7.3.6, x86-64, and rustc 1.100.1. A single release-profile run completed
both tests with zero failures. The one-minute load average was 74.63
during compilation and 70.08 immediately after the run. CPU isolation
was unavailable, so the results are reference observations from a loaded
host.

| Timed boundary | Samples | p50 (µs) | p95 (µs) | p99 (µs) |
| --- | ---: | ---: | ---: | ---: |
| Provider snapshot | 200 | 54.322 | 144.008 | 220.793 |
| Provider submission with an in-process fake guard | 200 | 0.110 | 0.121 | 0.141 |

Worker-to-server latency and native guarded submission were not measured.
The server projection read and picker reconfirmation remain unverified.

## Fixed-fixture Worker and provider measurement

Measure the Worker's initial current view in a separate case. Reuse the
in-process fake host in [the Worker observation tests](../../../apps/worker/tests/observations.rs).
It holds one typed pane `w1:p1` with session `bound`, agent label
`fixture-agent`, no pane label or activity, and no updates. The timer
starts before `WorkerObservations::subscribe` and ends after
`current_pane` returns. The interval includes the fake host cloning the
snapshot, Worker view construction, and the lookup. Fixture setup, pane
equality checking, and view teardown are outside the interval.

The historical run repeated both provider cases on the same machine with
the same release profile, warm-up, and sample count. The provider snapshot uses the
existing one-pane Unix socket fixture. The guarded submission fixture
uses target `pane`, session `bound`, text `text`, and a five-second
deadline created before each timed submission. The fake guard confirms
one handoff per iteration and the test checks the accumulated action
counts. No real input is sent.

```sh
cargo test --locked --release -p azami-worker --test observations measure_worker_snapshot_to_current -- --ignored --exact --nocapture --test-threads=1
cargo test --locked --release -p azami-plugin-herdr measure_provider_snapshot -- --ignored --nocapture --test-threads=1
```

Use fixture revision `d672c16` for both commands and the historical
guarded submission filter above. The baseline below identifies the
measured implementation, while the fixture revision supplies the test
entry point.

The test cases each discard 20 warm-up iterations and report nearest-rank
p50, p95, and p99 from 200 samples. These timings use different fixtures
and cannot be added to estimate end-to-end latency. The observation
report has a protocol definition, and the server has an in-process
projection. Worker-to-server observation transfer has no runnable
entry point at this baseline, so it has no measured value here.

The measurement used baseline
`af5fc302062f7eae92f69e16f44b610f4e40803b` plus the Worker test.
The SHA-256 digest of `apps/worker/tests/observations.rs` is
`a81f793762cc0f1812f184d9b00799218c0413fe3f2b30ac8844a670042989f9`.
The provider test sources match the three earlier digests.

All three tests passed in one sequential run on an AMD Ryzen 9 9955HX
with 32 logical CPUs, Linux 7.3.6, x86-64, and rustc 1.100.1. The
one-minute load average was 30.28 before the run and 30.91 after it.
The tests ran without CPU isolation. Treat each result as a shared-host
reference measurement.

| Timed boundary | Samples | p50 (µs) | p95 (µs) | p99 (µs) |
| --- | ---: | ---: | ---: | ---: |
| Worker subscription to current pane with an in-process fake host | 200 | 0.181 | 0.220 | 1.172 |
| Provider subscription to initial snapshot with a fake socket peer | 200 | 34.175 | 103.754 | 130.004 |
| Provider bounded submission with an in-process fake guard | 200 | 0.110 | 0.150 | 0.170 |
