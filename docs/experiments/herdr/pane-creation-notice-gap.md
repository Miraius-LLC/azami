+++
[[trials]]
date = "2026-12-21"
topic = "herdr"
trial_kind = "latency"
title = "Measure missing Herdr pane observation signals"
status = "On hold"
reason = "Herdr reports pane creation promptly and publishes no event for the tested session identity updates."
revisit_when = "Repeat the same fixture when Herdr publishes pane.updated for an accepted session identity change."
anchor = "results"

[[trials]]
date = "2026-12-21"
topic = "herdr"
trial_kind = "latency"
title = "Wake Herdr observation after a Claude session start"
status = "Adopted"
reason = "Bounded single-pane reads reduced median publication latency from 4,937.405 ms to 73.454 ms in the matched real-Herdr probe."
anchor = "claude-session-start-signals"

[[trials]]
date = "2026-12-21"
topic = "herdr"
trial_kind = "latency"
title = "Time a real Claude launch through Message delivery"
status = "On hold"
reason = "One end-to-end sample delivered in 727.109 ms. A matched control is needed to attribute latency to the startup hint."
revisit_when = "Repeat the same startup-to-delivery fixture with and without the hint, with at least five paired samples and five A/A controls."
anchor = "real-claude-launch-through-message-delivery"
+++

# Herdr pane creation and observation signals

> Historical fixture source at `0f062f052`: [`docs/experiments/herdr/fixtures/notice-gap`](https://github.com/Miraius-LLC/azami/tree/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/herdr/fixtures/notice-gap).

## Preregistration

Measure ten new panes in an isolated headless Herdr 0.9.5 session on
macOS. Establish the current Azami subscription and take its initial
snapshot before creating panes. Collect four workspaces, three tabs and
three splits. Compare the current subscription and a diagnostic subscription
covering workspace, tab and agent events on the same server and operations.
Use a separate late subscription to verify whether the initial snapshot
contains panes created ahead of the subscription acknowledgment.

Start timing immediately before each creation request and record its
response, event names, and whether the subsequent snapshot contains
the pane. Separately submit a synthetic agent session identity and
check whether the event carries a usable signal for an existing pane.
Use no real agent or model. A notice is timely within 250 ms of the
request response. Keep watching the diagnostic stream through the end
of the trial for late events. Keep the stable snapshot and five-second
reconciliation as invariants. If the supported schema and evidence show
a missing subscription, add only the events necessary to observe the
change and repeat the same fixture.

After the identity-only cohort, run a combined idle-state and changed-ID
report on the same ten panes. A separate pane-scoped subscription captures
`pane.agent_status_changed` for both cohorts. This follow-up distinguishes
a silent identity mutation from a status signal that the plugin can already
use or could subscribe to.

The first raw cohort showed a pane event for every creation and no
subscribed event for identity-only updates. For five sequential
identity-only samples, additionally run the baseline Rust
`observation::observe` implementation against the same real Herdr
socket. Wait for its initial snapshot before each report, then time the
actual published `PaneUpdated` carrying the new identity. The probe only
emits milestone timestamps and leaves the production wait unchanged.

For a targeted-read follow-up, reuse the ten-pane fixture with
`HERDR_GAP_CHECK_ORDERING=1`. On each pane, call `pane.get` once before
issuing the report and once immediately after its response, with the same
ID. Record whether each read contains the new session and the duration
of the read. The two orders represent an early sibling hook and a
post-report signal. The criterion is a correct ID on every post-report
read. Early reads must not supply that ID. This isolates the necessary
ordering and does not measure full Worker delivery.

For the Claude session-start mitigation, use the same real Herdr fixture and
the plugin's real observation loop. Run five quiet controls and five
early signals with a fresh synthetic Claude session in each pane, alternating
the cohorts. Hold the Herdr report for 75 ms after starting the fixture
signal. Time from sending the report to observing the new UUID. In one
additional negative control, hold the report for 1.2 seconds and check that
the observer still catches it during quiet reconciliation. The hook cohort
must publish every UUID before the five-second fallback and reach under
100 ms median post-report latency. The native hook's process validation
and full delivery are outside this timing boundary.

For the isolation follow-up, record one end-to-end timing from launching
real Claude Code in an isolated Herdr pane to the start of a delivered
synthetic Message in that conversation. Use the everyday candidate and
an empty loopback SQLite deployment. Record when the Worker exposes the
target, when seating finishes, and when the Message is written. A
loopback fixture serves fixed Claude responses, with network access to
remote model endpoints disabled. Keep a bounded deadline per milestone
and record any stop at its actual boundary. This single sample checks
reachability and elapsed time. A paired comparison is needed to
attribute any part of that time to the startup hint.

## Conditions

- Baseline Azami revision `6a711055fb1b771f015abb192b711d498bcd5058`,
  `plugins/herdr/src/observation.rs:34`, `:68`, `:280`, `:323` and
  `:346`. No Azami candidate. Both raw subscriptions observed the same
  operations concurrently. The five sequential plugin samples used five
  additional fresh panes and the unmodified observation implementation.
- Physical macOS 27.3 (26C62), Apple M1 Max, 10 logical CPUs. Recorded load
  averages were 12.35, 14.85 and 18.52. Background activity was uncontrolled.
  Machine dependence of publication latency is undetermined.
- Herdr 0.9.5 (source tag revision `2ecf19a92fc3a7fff75b6ce3655ef04f4625ec01`),
  binary SHA-256
  `b077adc578c6792dee34731cb5159a9cb64aa1afa32f8ffc4de7c79929a3b6b0`.
  Bun 1.5.0, Rust 1.100.1, debug test probe SHA-256
  `6f1df90970d0e78831f5fe0d9a104f3f8f7ce11255a6db20a34a4be660a0609a`.
  One isolated headless session with synthetic UUIDs in shell panes. Model
  calls and agent launches were zero. Native provider readiness was
  outside the fixture.

From a clean baseline checkout, copy the fixture directory outside the
checkout. Apply its instrumentation patch and build the test executable:

```sh
git apply --unidiff-zero <fixture-dir>/plugin-probe.patch
cargo test --locked -p azami-plugin-herdr --lib --no-run --message-format=json
bun <fixture-dir>/run.ts <herdr-binary> before <azami-plugin-herdr-test-binary>
```

Use the executable path in the test profile's `compiler-artifact`
message. Omit the last argument to collect only the Herdr wire events.
Raw JSON lines and inputs are adjacent to this record.

| Original | SHA-256 |
| --- | --- |
| [Wire samples and probe timestamps](fixtures/notice-gap/samples.jsonl) | `9311fea540254b8a7ebab115ccf232d52040f1fec9cb42469e2a330aa40ff832` |
| `fixtures/notice-gap/run.ts` at revision `6e8c8d74e` | `5856f6dcb6a50f7bed02b0bc42cab3b7d19be5114378eb89b298b9ac25ac6134` |
| `fixtures/notice-gap/run.ts` with the ordering control at revision `159edf24` | `a2387fca416766f003b438b83782695da73a9899216479695370ab08477a0783` |
| [Targeted-read ordering samples](fixtures/notice-gap/targeted-read-samples.jsonl) | `ba253d5a9331f5345bfc65d6596770881300677d866cbb8a79f43fef0f675146` |
| [First Claude session-start trial](fixtures/notice-gap/session-start-first.jsonl) | `d11f0384bdc647835782f896afc1a3c7f90d2224579f111f627eb8eda6b2b41c` |
| [Final Claude session-start trial](fixtures/notice-gap/session-start-samples.jsonl) | `a63b439c3d36e593d1c7119d42ec68b20ce796b29ee56e76a00a13b8af35b22b` |
| [Claude session-start probe](fixtures/notice-gap/session-start-probe.rs) | `a2dff46564412fbd5aee6718d82fa80ab5d4255f561458d7bf39ba7c362c5a8c` |
| [Current Bun fixture](https://github.com/Miraius-LLC/azami/blob/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/herdr/fixtures/notice-gap/run.ts) | `bcddae116d3c6efff4db3f813cc9742e1798d06826c03482571a67bab44b5d3f` |
| [Rust probe patch](fixtures/notice-gap/plugin-probe.patch) | `f317be88d5817e820af92ac9f3ce848bfad23815a4d158cdde63bad8b34161c5` |

## Results

| Operation | Samples | Result |
| --- | ---: | --- |
| Create workspace, tab or split after subscription acknowledgment | 10 | `pane_created` in 10/10, 19.389–108.657 ms from request start, median 67.187 ms. The broader stream also saw workspace, tab or layout events according to the operation. |
| Subscribe after the panes already exist | 1 | No creation replay. The immediate snapshot contained 10/10 panes. |
| First `pane.report_agent_session` on the created shell panes | 10 | Snapshot confirmed 10/10 UUIDs. Zero matching events in either global stream or in the pane-scoped agent-status stream. Zero late events in the final five-second observation window. |
| Combined idle state and replacement UUID on the same panes | 10 | Snapshot confirmed 0/10 replacement UUIDs and the streams stayed quiet. This cohort cannot establish how accepted combined reports behave. |
| First identity on a fresh pane after the real plugin's stable snapshot | 5 | All five updates arrived 5,006.442–5,011.244 ms after starting the report, median 5,006.891 ms. The raw snapshot confirmed each UUID immediately after reporting. |

These samples identify a reproducible missing notification for a controlled
identity update. The production occurrence rate across real agent launches
is unmeasured. A formal A/A run and a product A/B are unmeasured. Early fixture
attempts hit an unsupported event filter, an omitted split direction, and an
empty CLI output for a successful report. The first Rust probe reused a pane
with a previous identity and timed out without confirming the replacement.
The measured probe uses a fresh pane and requires immediate snapshot
confirmation before timing publication.

The targeted-read follow-up ran the same Herdr binary, Bun and physical
host with `HERDR_GAP_CHECK_ORDERING=1`, without the Rust instrumentation.
The ten matched reads before reporting returned the new ID in 0/10
cases (1.251–112.334 ms, median 3.677 ms). The reads started immediately
after the report response returned the new ID in 10/10 cases
(0.452–112.996 ms, median 5.116 ms). These are individual API read times
under uncontrolled background activity. The control confirms the required
ordering and the availability of a single-pane read. It does not compare
full Worker delivery or establish the ordering frequency of real hooks.

## Decision

Keep the existing subscription-first snapshot and five-second fallback.
Herdr's [report handler](https://github.com/herdrdev/herdr/blob/v0.9.5/src/app/api/panes.rs#L1599-L1642)
applies the reported identity via an internal event. That
[internal event handler](https://github.com/herdrdev/herdr/blob/v0.9.5/src/app/api.rs#L85-L92)
discards the returned pane updates. The
[state handler](https://github.com/herdrdev/herdr/blob/v0.9.5/src/app/actions.rs#L1728-L1753)
marks a session-reference change dirty and can return without a pane state
update when the effective state stays the same. In the fixture the
resulting snapshot is current and the subscribed stream stays quiet.

The smallest change is for Herdr to emit the existing `pane.updated`
event after an actual change to the identity visible in its snapshot.
The plugin already treats that event as an invalidation and reads a
stable snapshot. Keep the provider-specific interpretation in the Herdr
plugin. No production delta was tested.

### Existing local signals

Herdr's stock [Codex hook](https://github.com/herdrdev/herdr/blob/v0.9.5/src/integration/assets/codex/herdr-agent-state.sh#L51-L95)
and [Claude hook](https://github.com/herdrdev/herdr/blob/v0.9.5/src/integration/assets/claude/herdr-agent-state.sh#L53-L97)
each send the session update to Herdr from their own `SessionStart`
handler. A separate startup hook does not observe completion of that
request. A reread on the separate hook alone can therefore run before
the update. Prompt submission and Receipt arrive after input and cannot
wake observation for the first input. In a separate
[stock Codex clear trial](codex-clear-observation-window.md#results), the
new thread's startup hook arrived after the next prompt on all four
scored idle-then-prompt runs. That result covers clear, not initial launch.

At the initial develop revision, native
Claude qualification could already wake the Herdr subscription via `apps/worker/src/claude/observation.rs:478`
and `plugins/herdr/src/observation.rs:272`. Its installed lifecycle hook
covered clear (`apps/cli/src/hook_settings.rs:355`). The
comparison deployment revision `8b8732fd` also installs
`SessionStart(startup|resume|fork)`, but its ingress only acknowledges
this observation (`apps/worker/src/continuation.rs:106` at that revision).
An integration can use this as a hint once a provider independently
verifies the current foreground ID and its pane. The stock Codex path
does not expose that evidence to Azami through the same hook. The
owned-launch subscription represents Azami-managed launches.

Herdr's [`pane.get` response](https://github.com/herdrdev/herdr/blob/v0.9.5/src/api/schema/panes.rs#L449-L486)
does include the current session and can read a single known pane.
The missing part for the measured stock Codex case is a signal tied to
the correct pane that reaches Azami after the new ID is independently
visible. No local latency improvement is claimed from the source audit.

The
[2026-12-05 preview](https://github.com/herdrdev/herdr/releases/tag/preview-2026-12-05-47171967debc)
retains the [same report handler structure](https://github.com/herdrdev/herdr/blob/preview-2026-12-05-47171967debc/src/app/api/panes.rs#L1544-L1587).
It was read as source and was not executed.

### Claude session-start signals

With a one-second window and seven reads at nominal offsets of
0, 25, 75, 175, 325, 575 and 925 ms, the first matched run published all
five hinted sessions early. Its median of 137.505 ms missed the under-100 ms
condition. The five quiet controls took 4,939.700 ms median. The report
withheld for 1.2 seconds was still observed 3,797.289 ms after reporting.
The debug probe binary SHA-256 was
`683a3836b68a59418489594dcaa845b969cfb15270e2502f6eebe882b00334ec`.
This host was the one used for the original shell-pane measurements.

For the next run, keep the one-second bound, make the first six reads
25 ms apart, and space the final three farther apart. This moves a read
into the 75–175 ms gap that included the report in the first run.
Start waiting for the plugin publication concurrently with the report
and retain the independent snapshot check. Keep the original acceptance
threshold and repeat all eleven samples.

On the repeat, the quiet cohort published in 4,929.332–4,939.443 ms,
median 4,937.405 ms. With the early hint, the corresponding range was
51.562–159.660 ms, median 73.454 ms. Both cohorts published all five
UUIDs. The withheld report was published 3,807.912 ms after reporting,
within the first ordinary quiet refresh after the one-second hint
expired. The debug probe SHA-256 was
`31178adfc42b6c678f8fa29c1c09cca89589caf7a196e6bde37059cad026f32b`.
The baseline and candidate here differ only by whether the fixture
observer receives the simulated signal. Compare the same report request
start to observed change in both. The test drives the production
single-pane read and observation loop against real Herdr and uses a
synthetic Claude report. It does not time real agent startup, provider
qualification, managed IPC or Delivery.

To repeat this cohort, append `session-start-probe.rs` to the plugin's
`observation.rs` instead of applying the original probe patch. Build the
test executable with the same command and set
`HERDR_GAP_SESSION_START=1` when invoking the Bun fixture.

Adopt the bounded startup hint for Claude startup, resume and fork.
The shell hook carries a pane hint to the local Worker, which checks only
that pane for the expected ID and then wakes regular observation.
Seating and native input still require their established evidence.
The managed host uses its existing child control link and negotiates
support before forwarding the hint. Old children continue to reconcile
quietly. Stock Codex keeps the five-second quiet route until the upstream
signal is available.

### Real Claude launch through Message delivery

On 2026-12-21, the everyday debug build
`af69cd93e8b83db15865cf1d910f13763b2e6a5a` ran with Claude Code
2.1.353, Herdr 0.9.5, Bun 1.5.0, and Rust 1.100.1. The Azami executable
SHA-256 was `0e94032943313f537b7805ecae90493149dc6696774ddad546d82c721837de8a`.
The physical Apple M5 Pro ran macOS 27.3 (26C62). Load averages were
17.13, 17.98 and 18.21. Other work could be running. The earlier
everyday revision `2d0b643733303a611e37a191f26acb2d28755861` served
as the review baseline and was not timed end to end.

In the isolated pane, start `exec claude` using Herdr's Enter key API.
Time from sending Enter. A current entry from
`azami --json pane list --operator` and a matching Claude session in
`herdr pane get` mark observation. Seat that pane as the only
coordinator, then use `azami message write --all --operator` on the
isolated Server. A unique marker in the loopback Claude request marks
the start of the turn containing the Message. The fixture allows only
loopback access and uses one fixed response. The entry points are
`apps/azami/src/main.rs:138` (`run_hook_receipt`) and
`plugins/herdr/src/observation.rs:324` (`wait_for_session`).

| Milestone | ms from launch |
| --- | ---: |
| Worker exposed the Claude target | 397.115 |
| Team creation and seating completed | 427.815 |
| The Server recorded the Message | 444.304 |
| Claude began the turn containing that Message | 727.109 |

One loopback request contained the marker. There were zero external
inference calls. The earlier attempts stopped at the pairing
terminal, first-run consent, a Message argument error, and the Herdr
launcher readiness timeout. Those attempts contributed no timing
sample. The final run used the private project's canonical path,
approved only the synthetic key, and observed the pane directly.
The isolated pane, Herdr instance, Worker, database and credentials
were removed.

The raw [delivery sample](fixtures/notice-gap/session-start-delivery.jsonl)
has SHA-256
`2d348f6f162348101d20c340f2c009f987b65bb5102230ccb4ef2801ca463abd`.
A/A and A/B spreads are not measured for this end-to-end path. The
sample establishes reachability on this machine. The earlier paired
Herdr probe remains the evidence for the startup hint's speedup.
In a paired repeat, require each arm to deliver every Message and a
median improvement greater than the observed A/A spread before
attributing an end-to-end improvement to the hint.

## Revisit conditions

On a Herdr build that emits this signal, repeat the same ten creations,
ten identity-only changes and five plugin probes. Require 10/10 creation
events, 10/10 identity-change events within 250 ms of the report response,
and 5/5 matching plugin updates before the fallback. Repeat the
notification-withheld case once to verify that quiet reconciliation still
publishes the correct identity. A native readiness signal may also be
measured independently for the provider route that owns it.
