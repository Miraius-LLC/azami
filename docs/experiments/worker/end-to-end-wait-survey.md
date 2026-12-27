+++
date = "2026-12-21"
topic = "worker"
trial_kind = "latency"
title = "Measure Worker delivery, seating, and return paths"
status = "On hold"
reason = "Quiet Herdr reconciliation and the Message notice scan account for the longest observed waits."
revisit_when = "Repeat the same SQLite fixture with five or more samples per condition after changing the owning wait."
+++

# Worker delivery, seating, and return waits

> Historical fixture source at `0f062f052`: [`docs/experiments/worker/fixtures/end-to-end-wait-survey`](https://github.com/Miraius-LLC/azami/tree/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/worker/fixtures/end-to-end-wait-survey).

## Preregistration

At develop revision `285da01e8`, locate operations exceeding 100 ms and
look for fixed waits near one or five seconds. Use the real Server and
Worker with a temporary SQLite Ledger, a local Herdr protocol fixture,
and a scripted Codex App Server. The provider records a native input
request and never calls a model. Record timing at the CLI, Ledger,
Herdr response, and provider request when those boundaries are observable.
A provider request measures handoff to the fixture.

Measure fresh pane publication with and without a lifecycle event, seat
placement and first Task, warm Task and Message, a live Worker returning
after a Server restart, and a restarted Worker. Alternate event and
quiet conditions after one warm-up, with five samples per condition and
one fixture at a time. The baseline repeats estimate ordinary spread. This survey measures the existing implementation. Preserve attempted samples and
report failures as such. Cap each observable wait at 12 seconds and the
whole test at ten minutes. Do not propose removing a wait without an
observable replacement condition and the contract it must preserve.

For the managed replacement path, also run the existing installer
disconnect fixture once as a warm-up and five times as samples. Time from
the original child being ready to the new child's deliberately paused
first snapshot, then from that pause to the completed activation record.
The fixture checks that the Receipt socket inode survives and that the
new child opens admission. Its later forced shutdown is excluded.

## Conditions

The real Server and Worker used a local SQLite file and loopback HTTP on
an Apple M5 Pro with 18 logical CPUs, macOS 27.3 (26C62), Rust 1.100.1,
and a development-profile executable. The provider used Bun 1.5.0. The
shared runner serialized the trials. Observed one-minute load was
18.41–20.48. Unrelated background activity was uncontrolled. Each sample
used a fresh Ledger. Herdr was a Unix-socket protocol fixture. The mock
Codex endpoint recorded input and returned a reply without contacting a
model. There was no real TUI consumption or AgentHook Receipt measurement.

Baseline executable SHA-256
`5ba34e382ffabf903e2081632e5272585097e3eaa7e077ded7e762a7186f2a7c`.
The checkout reported dirty because of the temporary test appendix and
record. Product files matched `285da01e803230fc42195d3c01e144125cdea16b`.
There was no changed candidate. Repeated samples within each condition
provide baseline variation. The event comparison varies fixture input on
the same binary. Machine independence is unverified.

The fixture makes the pane available, waits until the Server reports its
binding, places the seat, then creates the first Task. A Task already
pending before seating is out of scope. Polling the observation and
readiness adds up to approximately 5 ms and 50 ms respectively. Timestamps
are local Unix milliseconds, with monotonic stages in the managed fixture.

### Reproduce

In a disposable checkout of the pinned revision, apply
[the test appendix](fixtures/end-to-end-wait-survey/survey.patch)
with `git apply --unidiff-zero <patch>`. It uses the existing SQLite,
enrollment, and Server fixture in `apps/azami/tests/shared_entry_compat.rs`.
Use this command inside the shared runner.

```sh
AZ_SURVEY_BUN="$(command -v bun)" mise exec -- cargo test --locked -p azami \
  --test shared_entry_compat worker_wait_survey -- --exact --nocapture
```

Then run [the managed calibration commands](fixtures/end-to-end-wait-survey/managed.sh)
using the unchanged test in `apps/azami/tests/worker_receipts.rs:2152`.
Its deliberately suspended shutdown happens after activation and is
outside the measured interval.

## Results

Ten usable fresh-fixture samples included five event and five quiet
cases, plus one warm-up. The managed fixture produced five samples and
one warm-up. Both runs exited 0. Earlier harness attempts stopped before
recording measurements due to an invalid Rust string escape, two moves
from borrowed fields, and a missing CLI `--acceptance` argument.
No product failure was discarded.

All times are milliseconds. The observed maxima also equal nearest-rank
p95 and p99 at these sample counts. Potential savings are estimates.

| Operation | n | p50 | Max | Cause and protection | Observable condition and potential effect |
| --- | ---: | ---: | ---: | --- | --- |
| New pane to first Task, no lifecycle event | 5 | 5,045 | 5,048 | The five-second quiet snapshot refresh discovers missed events. `plugins/herdr/src/observation.rs:34`, `:277`, `:346`. | A matching lifecycle or verified native readiness signal can request the stable snapshot immediately. The event cohort reached input in 48 ms p50. Keep reconciliation when neither signal exists. |
| New pane to published observation, no event | 5 | 4,999 | 5,005 | Same quiet refresh. Pane availability to snapshot request took 4,997 ms p50. Snapshot to publication took 2 ms p50. | This is the largest component of the preceding row. A signal must still trigger the stable snapshot check. |
| Message write to provider input | 10 | 939.5 | 958 | The write commits the body and notice. The Worker subscription finds it on the one-second scan. `apps/server/src/workers/team_messages.rs:104`, `apps/server/src/workers/registry/messages.rs:11`, `apps/server/src/workers/registry.rs:1801`, `:2154`. | After successful notice commit, wake the relevant subscription and allow the next scan to run. Keep the lost-signal fallback and existing generation and reservation checks. Registration to reservation was 882–914 ms, with 901.5 ms p50. |
| Managed Worker replacement to active | 5 | 414.6 | 429.2 | 386.9 ms elapsed before the new snapshot and 28.0 ms from pause to completion. The first stage combines fingerprints, pin/copy, protocol probe, retirement and process launch. The second includes the fixture's 25 ms status sampling. `apps/azami/src/managed_worker.rs:718`, `:1211`, `:1300`, `:1344`. | An immutable pinned image with matching verified identity may permit reuse. Retirement and readiness still need confirmation. The stage does not isolate a fixed wait or a measured saving. |
| Server restart to renewed observation on same Worker | 10 | 149.5 | 211 | Ready probe after 56 ms p50, followed by 94 ms p50 to renewed observation. Backoff selected 135.5 ms p50. Retry start to connected was 2 ms p50. `apps/worker/src/connection.rs:674`, `:1497`, `packages/config/src/worker_deployment.rs:30`. | An authenticated ready signal for the same origin could interrupt the residual sleep. Backoff protects a down Server from repeated connection attempts. No readiness signal was available in this flow. |
| New pane to first Task, event sent | 5 | 48 | 49 | The lifecycle event requests a snapshot before seating and ordinary Task delivery. `plugins/herdr/src/observation.rs:277`. | Observation took 1 ms p50 in this cohort. |
| First Task write to provider input | 10 | 38 | 41 | Issue and live reservation share a timestamp. The Worker binds and admits before input. `apps/server/src/workers/registry.rs:940`; `apps/worker/src/delivery.rs:1435`, `:1468`, `:2423`. | No long wait with a verified live binding. |
| Warm Task write to provider input | 10 | 35.5 | 43 | Same reservation, binding and admission. | No long wait in this condition. |
| Foreground Worker stop/start to renewed observation | 10 | 28 | 30 | A new Worker subscribes and publishes a snapshot. `apps/worker/src/connection.rs:529`, `:585`. | No fixed wait found. |
| Seat placement after observation | 10 | 6 | 7 | The Server commits the seats against observed binding revisions. | No long wait once a revision is available. |
| New pane to published observation, event sent | 5 | 1 | 2 | Lifecycle event triggers the existing stable snapshot. `plugins/herdr/src/observation.rs:277`, `:346`. | The event avoids the quiet reconciliation interval. |

Warm CLI return was 16 ms p50 for Task and 17 ms for Message. Message
reservation-to-input was 24 ms p50 and 41 ms max. Warm Task was 23 ms p50
and 29 ms max. This places the measured difference before Worker dispatch.
The workload submits Message at approximately the same point in the
scan cycle. It does not establish the distribution for randomly timed or
production sends.

### Evidence

| Evidence | SHA-256 |
| --- | --- |
| [Delivery and observation samples](fixtures/end-to-end-wait-survey/samples.jsonl) | `cab67a3f39cccf8a96dac9cd1e8c9bca189e43070bc477675b86512a4d73a4d5` |
| [Reconnect event samples](fixtures/end-to-end-wait-survey/reconnect-samples.jsonl) | `abf6e35d48cf53d33df25a52e24150be807b26c1b9c758c1e68393b36df9b17f` |
| [Managed replacement stages](fixtures/end-to-end-wait-survey/managed-samples.jsonl) | `6459997f7ede86b08b37900ffdc7efd3fa7d418a6474830f4800d5c2782d121f` |
| [Test appendix](fixtures/end-to-end-wait-survey/survey.patch) | `80f3ad3a5f7b0312712c9e7c1a5dd0b13497ba2d2d1a435bedbac3bfdb35b80b` |

The journals retain stage timestamps and Event kinds without disposable
process identities. Run [the summary](https://github.com/Miraius-LLC/azami/blob/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/worker/fixtures/end-to-end-wait-survey/summarize.ts)
with the evidence directory as its first argument. The running fixtures
stopped the Server, Worker and provider tasks, removed their temporary
Ledgers, and left no survey process. The test appendix was removed from
the source tree after the run.

### Follow-up on an isolated real Codex restart run

On December 25, the observer waited 5,097 ms for the list to include a
newly opened Herdr window in one of ten real Codex restart scenes on
`94188e1b44537dea3d7f4e1ee02d4b3c6d34f953`. The arm used a clean build,
macOS arm64, SQLite, and a dedicated Codex App Server. Before the first
Worker replacement, 55 `pane list` invocations returned exit 15 in
4–6 ms each (median 5 ms). The next returned exit 0 with the expected
window. The archived scene transcript's SHA-256 is
`02b7f8c2b4ea106c7dbbd369662deb51cd21ce56d882a67ee011bc0586de74ce`.
This is one observation. A/A variation and a real product candidate
comparison for window publication were not measured.

The existing notification and quiet cohorts above reproduce the time
scale without relying on the Worker heartbeat. A paused-clock provider
test on `90d3bec23bcf83ced51e0e1ed3220c05c8e74b65` compares the
same window gaining a Codex session in a snapshot, with and without
a lifecycle notification. The test starts from a published window
without a session and checks the request time and the first adopted
session. One run per condition requested the snapshot at 5,000 ms
without the event and at 0 ms with the event in virtual time. Both
returned the same session. The test exited 0. This probe isolates the
observation stream. The real run did not record the lifecycle event, the first valid Codex thread response,
or the applied Server observation. It is consistent with the quiet
refresh fallback, but cannot identify which signal was absent or late.
The separate [idle registration survey](../herdr/idle-agent-session-registration.md)
observed that Herdr exposed no idle Codex ID through roughly 20 seconds.
A dedicated App Server returned a loaded thread with no user input in
that survey. These are separate signals. A launch or first-input notice
does not establish when an idle thread first becomes readable.

### App Server notification control

A real Codex 0.180.0 App Server sent `thread/started` to an independently
initialized observer when a separate real TUI started a new conversation.
The observer had first read an empty `thread/loaded/list`. Once the event
arrived, both the observer and a third connection read the same loaded
thread ID. The TUI received no input. A separate RPC client that called
`thread/start` produced the same notification. Both trials used a fresh
Codex profile, a private Unix socket, and denied outbound IP connections.
There was one run per case, both exit 0. The observer read the event at
450 ms in the TUI run and 201 ms in the RPC control, measured from the
fixture start. These are observed read times, without an A/A comparison.
The transcript SHA-256 values are
`42814eeb1342697c4ad1f6a9819a4f35e9cda626c325c4f4454520ec55c94610`
and `b5358e9e41b35171d9d23cec0eba6e4e8fa3330157825e782e27d8913a4d1b91`,
respectively.

The notification can wake the existing refresh after checking for one
selectable thread on the same authenticated connection. This applies
when the Worker already reached the dedicated App Server and found it
empty. It does not infer readiness from a listener socket alone.

## Decision

On hold. Test a post-commit Message wake first, preserving periodic
discovery for missed signals. Consider an earlier Herdr snapshot only on
routes with independent readiness evidence. The original timing trial
did not change product behavior. The follow-up adds a readiness wake
for a verified dedicated App Server connection that reported no threads.
Quiet reconciliation still covers windows for which no such connection
was identified. No product timing comparison for this wake has run yet.

## Revisit conditions

Repeat with five or more samples per condition and randomized Message
arrival phase. Verify the same target, body and input count, including
a deliberately missed wake. For Herdr, compare the same open-to-observed
entry point with a real native readiness signal in an isolated host,
while retaining the quiet recovery case. For managed replacement,
separately time the fingerprints, image copy, protocol probe, retirement
and readiness before deciding which work can be reused.
