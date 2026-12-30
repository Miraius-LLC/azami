+++
date = "2026-12-29"
topic = "herdr"
trial_kind = "diagnosis"
title = "Measure lifecycle events within the snapshot budget"
status = "On hold"
reason = "The passive sample had events in 0 of 300 intervals. A separate live projection withdrawal had no recorded trigger."
revisit_when = "Repeat the same six-filter passive sample during active work and compare 300 two-second intervals with the greater-than-10% threshold."
+++

# Herdr lifecycle event density

## Preregistration

Count how often the Herdr event stream contains a lifecycle event within a
two-second interval. The baseline timeout policy keeps eligible pane rows
when a quiet snapshot expires and withdraws the view when a lifecycle
event invalidates that refresh. Screen a change to per-pane withdrawal if
more than 10% of consecutive two-second intervals contain an event.

Open one read-only subscription on the live workstation with the six
filters used by `subscribe_lifecycle` in
`plugins/herdr/src/observation.rs:1589` at `c4f73464d`. Start the
monotonic clock when the successful `subscription_started` response
arrives. Count 300 consecutive half-open intervals, with no warm-up or
overlap. Record the event type and receipt time, then discard the payload.
Stop and mark the run incomplete if the connection closes, the stream
reports a gap, or it delivers an unexpected envelope. Send no snapshot or
pane commands.

## Conditions

The live macOS 27.3 workstation had an Apple M1 Max with 10 logical CPUs.
The installed Herdr binary reported version 0.9.5 and its SHA-256 was
`b077adc578c6792dee34731cb5159a9cb64aa1afa32f8ffc4de7c79929a3b6b0`.
The running process image was not independently identified.
The sampler used the running terminal's Unix socket and the same
`events.subscribe` request as the Worker, through a standalone Ruby 4.1.0
Unix-socket reader. Pane count, background activity, and snapshot response
time were unmeasured. This was one baseline sample, with no candidate, paired
comparison, or A/A control.

### Source findings

- The current reader consumes lifecycle events both before entering a
  refresh and while reading the snapshot. The first case triggers a refresh
  with retention disabled. In the second, the event invalidates that
  snapshot attempt and disables retention if the budget expires.
  See `plugins/herdr/src/observation.rs:1253–1259,1629–1640`.
- The existing selection parser recognizes the affected pane on creation,
  update, close, exit, and agent detection. A move has both a previous and
  a current pane ID. A future retention change can withdraw those rows when
  the targets are readable. When the stream reports a gap or loses its
  connection, the affected set is no longer known.
  See `plugins/herdr/src/observation.rs:2307–2341`.
- A matching update needs both the same window and the same nonempty
  conversation. The window comparison must use the existing socket
  namespace and terminal identifier. The registered owned launch is
  separate evidence, so an update without a readable conversation is
  insufficient to establish that the pane stayed on the same conversation.
  See `plugins/herdr/src/observation.rs:1041–1051,1657–1662,1671–1691`.
- The native qualifier and local refresh notification carry no pane ID.
  The dedicated Codex readiness map has pane keys, but its current return
  value drops them. A targeted response to the latter can carry those keys
  forward. The native notification needs a targeted signal to make the
  same distinction.
  See `packages/plugin/src/worker.rs:156–157`,
  `apps/worker/src/claude/qualified/observation.rs:621–625`, and
  `plugins/herdr/src/observation.rs:695–709,1242–1257`.

## Results

One subscription completed. The counted interval started at
2026-12-28T16:35:36.356Z and lasted 600 seconds. The collector exited after
600.015 monotonic seconds. No lifecycle event was received.

| Received type | Count | Two-second intervals with this type |
| --- | ---: | ---: |
| `pane_created` | 0 | 0 |
| `pane_updated` | 0 | 0 |
| `pane_closed` | 0 | 0 |
| `pane_moved` | 0 | 0 |
| `pane_exited` | 0 | 0 |
| `pane_agent_detected` | 0 | 0 |
| Any subscribed type | 0 | 0 of 300 (0.0%) |

Afterward, a disposable Unix-socket fixture sent two updates with the
subscription acknowledgment in one write and a close in the following
interval. The same reader counted all three frames in two intervals and
stored only type, UTC, and elapsed time. The first fixture attempt exited
before serving its acknowledgment because it used a block with
`UNIXServer#accept`. It ran only against the disposable socket. An explicit
accept completed the control.

The live subscription closed normally at the end of the run. Maintainers
hold the original event journal and summary under their checksums:

- Event journal SHA-256
  `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855`
- Summary SHA-256
  `04c00de40c3a55fefde810d429686892e597ec87c42834fd5b0e3da2f1120a9c`

### Event and wake controls

An isolated Herdr 0.9.5 server confirmed that the same six filters receive real
events. Creating a window, changing its terminal title, and closing it each
produced one event. Renaming its label produced none.

A paused-clock fixture on `c4f73464d` then counted what starts a refresh with 25
windows. A steady minute had 11 timer refreshes. Seven spaced native
notifications caused 7 of 13 refreshes, and seven batches of 25 caused 14 of 20.
A shared Codex readiness change caused 1 of 12. Delaying the snapshot to 2,050
ms after either local wake ended in an observation gap. These are injected
schedules, so they give no rate for a working host.

## Decision

The passive sample did not pass the greater-than-10% screening threshold.
This fraction describes received Herdr events in fixed intervals on the
sampled workstation. The sample did not count Worker-local wakeups, examine
intervals containing actual snapshot failures, or establish event density
on another machine with 25 active panes. Machine dependence remains
undetermined.

A separate live observation, sampled roughly one minute apart, showed one
Worker's projection changing from 25 rows to 3 and back to 25. Two other
Workers stayed at 19 and 12 rows. The cause of the withdrawal was not captured.
This established the impact of a bulk withdrawal, independently of the
event-density count. The unshipped per-pane candidate `e0643f7ed` was tested
with 25 panes under one update
per second during five minutes of snapshot timeouts. Matching updates retain
their existing rows and a close withdraws only its pane. A changed or missing
conversation invalidates the addressed pane. Global gaps and local wakeups
without a pane association still require a fresh snapshot. Exhausting all
eight stable-read attempts also retains its existing gap behavior.

## Revisit conditions

Repeat the same 300-interval, six-filter sample during active work.
Apply the greater-than-10% threshold to the fraction of intervals with at
least one event. Measuring overlap with actual snapshot timeouts or
Worker-local wakeups requires separate instrumentation.
