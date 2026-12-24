+++
date = "2026-12-25"
topic = "herdr"
trial_kind = "latency"
title = "Measure idle Herdr session registration for real agents"
status = "On hold"
reason = "Idle Claude registered by 34 ms after detection, idle Codex had no Herdr ID, and stock first input emitted an ID-bearing notice in both revisions."
revisit_when = "Measure verified Worker adoption and first Task delivery under the same idle-then-input schedule before changing the budget."
+++

# Idle Herdr session registration for real agents

## Preregistration

Measure when Herdr exposes a conversation ID after it detects a real
agent. Compare native and `azami agent create` launches of Claude Code
2.1.358 and Codex 0.180.0 on Herdr 0.9.5. Use Azami
`c512d2aa7f372fe2f985204df66c266ef89d9b01` throughout. The one-second
budget was chosen from substitute-agent observations. Treat one second as
enough for an observed cohort only if its IDs are readable within that
budget, with allowance for the 100 ms reconciliation interval. Keep an
idle launch with no visible ID as a censored observation.

Run five rounds of four fresh, serial launches on one arm64 macOS host.
Use a fresh home and profile, isolated headless Herdr, a disposable
SQLite Ledger and an enrolled local Worker for each run. Install the
released Herdr integration into the disposable profile. Keep real model
credentials out of the profiles and restrict agent network access to
the fixture's loopback endpoints. Start the TUI but send no prompts,
commands or Tasks after launch.

The disposable Rust runner derives from
`c35d6bd53b54fcf929540abb8255eb10e7d93fc6`. Build
`cargo build --locked -p azami-e2e --bins` and
`cargo build --locked -p azami-plugin-herdr --example e2e` with
Rust 1.100.1. Set `AZAMI_E2E_AGENTS=real`,
`AZAMI_E2E_LEDGER=sqlite`, `AZAMI_E2E_TEAM=claude-code` or
`codex`, and set `AZAMI_IDLE_LAUNCH` to `owned` or `stock`.
Set `AZAMI_TEST_CLAUDE` and `AZAMI_TEST_CODEX` to the actual
executables and `AZAMI_E2E_HOST` and `AZAMI_IDLE_HERDR` to the
Herdr executable. Set `AZAMI_HERDR_EVENT_TAP=1` and invoke the
instrumented example with `<azami-binary> idle-id-probe`.

Use the first matching `pane.agent_detected` event on a dedicated
subscription as time zero. Read the same pane with `pane.get` about
every 20 ms for 20 seconds after launch. Bracket first visibility by
the last negative request and the first positive response. Preserve
early-positive, missing-detection, timed-out, blocked-startup, and
aborted attempts separately. The primary metric is detection receipt
to first positive readback. These measurements cover Herdr visibility
and do not time Worker adoption or the first delivered Task.

The reconciliation interval and deadline are in
`plugins/herdr/src/observation.rs:50–55` and the deadline is assigned
at `plugins/herdr/src/observation.rs:82–85`.

### First input and eligible-pane follow-up

Keep the original four idle conditions intact. On the same machine and
toolchain, compare an unmodified `801970acda5fa382c58713b6538ffdac1540fbf1`
binary with the candidate. Use stock Codex, alternate the binary order
by round, and collect five launches per revision. Use the same fixture
sentence and send Enter at least two seconds after the target is first
observed as Codex. Check the independently captured event to confirm
that the prompt followed the one-second window.

Start a separate, steady fixture caller before launching the measured
window. Confirm the caller's inventory route before timing. Poll public
`azami --json pane list` from that caller alongside the read of the
measured pane. Require the target label and `seating.status=ready`.
Record the Enter request, the first read of Herdr's ID, the first ready
inventory response, and the prior negative samples. Record missing
signals separately through the post-input observation deadline.
Read the isolated Codex transcript to confirm the fixture sentence
appeared once. The local model stub is the only model endpoint.

Repeat the inventory observation with five candidate
`azami agent create codex` launches. Send no input in these samples.
Compare the moment the target is ready in the inventory with whether
Herdr exposes the conversation ID. The inventory measures seating
eligibility, so this trial does not exercise Task delivery.

## Conditions

A physical 10-core arm64 Mac ran macOS 27.3 (26C62), Herdr 0.9.5,
Claude Code 2.1.358 and the pinned standalone Codex CLI 0.180.0. The
Codex executable SHA-256 was
`80203a1d83c9e8ec14ae4089f33adc3cd0d9df1007498cb129f14b2fe811316c`.
Both Azami builds were clean optimized builds. The runner was built in
the development profile. One trial ran at a time through the shared
job slot. Background activity was not controlled. Stock Codex used
`--no-daemon` to keep the TUI independent from the account's App Server.
The process running the real agent remained confined to its disposable
profile and permitted loopback services. The managed Claude launcher
used its normal private startup socket, and its child entered the
sandbox through a temporary launcher shim.

Initial preflight attempts used the pane-read response as JSON when the
Herdr CLI returned text, and the first sandbox configuration rejected
the managed Claude launcher's temporary socket. The raw preflight
outputs were retained separately. The scored runs used the corrected
harness.

## Results

### Idle launches

All 20 trials reached the startup screen, observed Herdr detection,
recorded zero user inputs and exited successfully. Times are first
positive `pane.get` response minus independent detection event receipt.
Negative values mean the ID was already readable before the event.
Censoring is measured from detection to the last negative request.

| Agent | Launch | Minimum (ms) | Median (ms) | Maximum (ms) | ID absent at deadline | Absent through (s) |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Claude Code | Azami | -178.999 | -137.078 | 33.884 | 0/5 | — |
| Claude Code | Stock | -224.201 | -220.359 | -187.541 | 0/5 | — |
| Codex | Azami | — | — | — | 5/5 | 19.658–19.822 |
| Codex | Stock | — | — | — | 5/5 | 19.703–19.804 |

The observed p95 and p99 are each the maximum with five samples under
nearest-rank reporting. These are descriptive samples on one machine.

### First input and selected target visibility

All 15 follow-up launches exited successfully. The stock runs sent the
fixture sentence once per trial, 2,145.698–2,297.131 ms after detection.
The one-minute load averages were 4.04–9.55 for idle launches and
4.28–7.02 for the comparison.

| Stock Codex revision | Enter to first readable Herdr ID, min/median/max (ms) | Enter to first ID-bearing pane.updated, min/median/max (ms) | Enter to first post-input ready response, min/median/max (ms) | Ready before input |
| --- | --- | --- | --- | --- |
| 801970ac | 286.970 / 300.273 / 305.073 | 258.242 / 297.578 / 304.292 | 71.322 / 72.521 / 74.016 | 5/5 |
| c512d2aa7 | 288.635 / 296.299 / 301.547 | 218.918 / 325.950 / 351.174 | 70.870 / 73.246 / 76.270 | 5/5 |

In all ten stock trials, the target was already ready before the first
agent detection notice. No sampled post-detection inventory response
lost that status. Each first input was followed by an ID-bearing
`pane.updated`, a notification already selected by the Worker.
The small difference in medians is within the observed sample spread
and read interval.

The candidate's managed Codex returned ready on the first inventory
probe in 5/5 idle trials, 36.075 / 39.671 / 42.531 ms from the launch
request. These five runs contained zero user inputs. Herdr still
showed no ID after 19.687–19.807 seconds from detection. Public
`pane list` can offer a verified empty window and does not expose
the conversation ID. Its ready row alone cannot establish where a
session binding came from or when Task delivery became possible.

In a separate confirmation launch, the target first appeared ready at
37.125 ms. One loaded thread was returned by the dedicated App Server's
`thread/loaded/list` at 20,037.419 ms from launch. Herdr's last read
before that request still held no ID, and the transcript contained zero
user inputs. This confirms the pre-input source exists on the isolated
managed route. It does not timestamp when the Worker adopted the ID.
The product qualifies the dedicated App Server as a conversation
source in `plugins/herdr/src/observation.rs:417–481`. The public
inventory can also offer an empty selectable target through
`apps/azami/src/main.rs:2220–2240`.

The clean Azami release SHA-256 values were
`5a4b409cd64deaaa39406f4ad7ba506a6d1fccc51d0656416009f827a22bd330`
for 801970ac and
`7257580477fc54fe0ee8b75f14bc3ba1633c0f035a81ace7b233fd75521304b0`
for c512d2aa7. The private idle and follow-up raw logs and runner patches
are identified by SHA-256 manifests
`d9a62d9be3e6d2e243e3ee257d4ba32edce7a6705b7d13085711ac666078fe53`
and
`366eaac949f6a7ed2354d5b8b3c417a3dc9c68800b87ece0e88f67614b9b070c`.
Ask the maintainers for the original manifests. Fixture processes
released the execution slot after the 36 scored and diagnostic launches.

## Decision

Keep this measurement as evidence for the current one-second budget.
It covers all observed idle Claude launches. Waiting longer has no
observed idle-registration bound for either Codex launch. The first stock
input was deliberately sent after the budget expired. Under these
conditions, the existing ID-bearing notification arrived in both
revisions, and public visibility showed no five-second gap. This test
does not establish actual first-Task delivery latency or a minimum
sufficient retry window across machines.

## Revisit conditions

If first-Task delivery remains delayed, repeat both stock revisions
under the same idle-then-input schedule and record session adoption
and delivery in addition to inventory and API notifications. For managed
Codex, tie the dedicated socket's loaded thread to the Worker binding
before sending a Task. Keep the two measurements separate from public
eligibility and preserve unprompted launches as the idle control.
