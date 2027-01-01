# Worker experiments

Experiments for the Worker in `apps/worker`.

[Experiment guide](../README.md) · [Improvements index](../improvements/README.md)

## Records

- [Single-process Worker conversion rehearsal](stage-one-managed-rehearsal.md)
- [Earlier reconnect probe after a renewed connection](established-reconnect-first-probe.md)
- [Direct TLS Worker acceptance](direct-tls-worker-acceptance.md)
- [Verify a Member's local pane and session](member-local-binding.md)
- [Worker connection lifecycle](worker-connection-lifecycle.md)
- [Worker observation continuity](worker-observation-continuity.md)
- [Worker connection recovery](worker-recovery.md)

<!-- Generated topic decisions -->

## Adopted

| Date | Category | Title | Decision | Reason | Details |
| --- | --- | --- | --- | --- | --- |
| 2027-01-01 | Latency | Settle an abandoned Claude restart once | Adopted | An abandoned replacement sends one Unseated report instead of two. On PostgreSQL 19 the paired median saving was 2.512 ms. SQLite stayed within its A/A variation. | [Record](../worker/abandoned-claude-restart.md) |
| 2027-01-01 | Latency | Run the macOS Worker service without launchd throttling | Adopted | Under 40 busy processes, throttled lookups were refused 548 of 570 times and unthrottled lookups 0 of 1,538 times. | [Record](../worker/service-process-type.md#preregistration) |
| 2026-12-31 | I/O | Cost of Antigravity status discovery without active windows | Adopted | Missing directories skip the blocking scan, and one sweep removes every ended callback in the fixture. | [Record](../worker/antigravity-status-discovery.md) |
| 2026-12-31 | Latency | Advance Codex observation when a loaded thread closes | Adopted | In one quiet run per build, the close-triggered probe observed the restored conversation 1 ms after it became the sole eligible thread, with one exact delivery. | [Record](../worker/codex-thread-close-observation.md) |
| 2026-12-31 | Latency | Separate old Message rechecks from fresh input after reconnection | Adopted | Both simulated routes started fresh input with zero virtual wait while preserving FIFO and checking every old offer. | [Record](../worker/message-reconnect-input-order.md#preregistration) |
| 2026-12-30 | Latency | Bound parallel Codex window verification | Adopted | Verification of 34 unresponsive candidates fell from 5.178 s to 0.762 s, and 50 fell from 7.616 s to 1.066 s. All candidates were still checked. | [Record](../worker/codex-window-verification.md) |
| 2026-12-30 | Diagnosis | Retire the unused Unix owned Codex relay | Adopted | Default and seat-selected managed launches bypassed the legacy relay. The managed Worker replacement fixture covered delivery on the current path. | [Record](../worker/retired-unix-owned-codex.md) |
| 2026-12-28 | Latency | Trace Message start evidence through a held Codex turn | Adopted | Two notices sent about 34 seconds into a 61-second held turn fell to zero in both runs, and the second Message still reached the same turn within 76 ms. | [Record](../worker/busy-codex-message-timing.md#held-turn) |
| 2026-12-28 | CPU | Share a fresh PID enumeration within each Worker observation sweep | Adopted | In the 13-pane fixture, the candidate cut full PID enumerations from 13 to 1 per complete sweep in each Worker process and showed no slower pane appearance or removal. | [Record](../worker/managed-worker-sweep-pid-enumeration.md) |
| 2026-12-27 | Latency | Observe Claude socket delivery in the transcript | Adopted | Enqueue appeared in all twenty writes and the applied records depended on turn state. Use matching rows as positive evidence only. | [Record](../worker/claude-socket-transcript-evidence.md) |
| 2026-12-27 | Latency | Wait for managed Worker window lookup capacity | Adopted | One deadline-bounded admission queue eliminated both reproduced silent drops without a measured single-command regression on the test host. | [Record](../worker/managed-window-lookups.md) |
| 2026-12-24 | Memory | Release the idle dedicated Codex launcher runtime | Adopted | The median paired owner footprint fell by 6.05 MiB while guardian footprint stayed within 32 KiB. | [Record](../worker/codex-window-launch.md#idle-launcher-runtime) |
| 2026-12-24 | CPU | Measure Worker CPU while an approved terminal is absent | Adopted | Keep the approved endpoint attached and reuse the existing bounded observation retry. | [Record](../worker/late-terminal-adapter-cpu.md) |
| 2026-12-21 | Latency | Measure Codex pickup lookups in legacy rollouts | Adopted | The live App Server found a recent input in one RPC and needed eight to exhaust the same rollout. Bound repeated scans and keep incomplete input unknown. | [Record](../worker/codex-legacy-history-pages.md) |
| 2026-12-21 | Memory | Check the dedicated Codex launcher and live Message route | Adopted | The opt-in four-process launch cleaned up after either owner died, and isolated Server and Worker Messages reached real Codex. | [Record](../worker/codex-window-launch.md) |
| 2026-12-21 | Latency | Probe earlier after an established Worker connection drops | Adopted | A bounded probe saved 103.0 ms paired median to the first fenced reoffer after short replacement. | [Record](../worker/established-reconnect-first-probe.md#preregistration) |
| 2026-12-21 | Memory | Dedicated Codex launch follow-up | Adopted | The historical candidate kept the opt-in route, with a smaller owner footprint and an observation-driven first offer. The normal profile route remained available. | [Record](../worker/historical-native-window-delivery.md#dedicated-codex-launch-follow-up) |
| 2026-12-21 | Latency | Measure managed Worker image pinning on Linux | Adopted | The repeat after the reservation found a 1.40 ms paired median difference within A/A variation. Keep direct copying under the existing supervisor ordering. | [Record](../worker/managed-image-pin.md) |
| 2026-12-21 | Memory | Measure native Codex launcher registration footprint | Adopted | Busy delivery and one Receipt passed in both topologies. The launcher footprint change was within the baseline repeat spread. | [Record](../worker/native-codex-launch-registration.md) |
| 2026-12-20 | CPU | Measure native Claude terminal discovery with 30 windows | Adopted | A single-window recheck used 55 microseconds of CPU; 30-window polling stayed below the preregistered threshold. | [Record](../worker/ordinary-claude-terminal-discovery-cpu.md) |
| 2026-12-18 | Latency | Measure managed Worker reconnection stages | Adopted | Remove one retirement check RPC from ordinary managed reconnection while preserving the replacement check and fresh observation. | [Record](../worker/managed-reconnect-stages.md#results) |
| 2026-12-17 | Latency | Verify Codex thread lookup on the queue endpoint | Adopted | Only the live queue endpoint found the fresh thread. Its warm reads completed within the probe budget without starting another Codex process. | [Record](../worker/codex-store-route-probe.md#preregistration) |
| 2026-12-15 | Diagnosis | Diagnose managed Worker startup with software SHA-256 | Adopted | Optimizing the existing SHA-256 implementation keeps the same image checks within the existing deadline on the tested Linux configuration. | [Record](../worker/managed-startup-sha256.md#preregistration) |
| 2026-12-15 | Latency | Measure the private Message notice queue | Adopted | Three slots cut the median paired four-Message burst by 2.69 s outbound and 2.98 s inbound, with each notice enqueued once. | [Record](../worker/message-notice-burst.md#preregistration) |

## Declined

| Date | Category | Title | Decision | Reason | Details |
| --- | --- | --- | --- | --- | --- |
| 2027-01-01 | Diagnosis | Count full process listings behind seated commands on macOS | Declined | Seated Claude Code commands caused no full process list. Antigravity commands make three, but the later two belong to replacement checks. | [Record](../worker/seated-command-process-enumeration.md) |
| 2026-12-30 | Latency | Reuse the macOS process table for foreground verification | Declined | At about 1,400 PIDs, retaining the table raised warm enumeration p95 from 16.07 to 17.65 ms and concurrent p95 from 20.22 to 38.52 ms. | [Record](../worker/macos-pid-enumeration.md) |
| 2026-12-21 | Memory | Compare managed and single-process Workers | Declined | Single-process PSS fell by 17.02 MiB, but a stopped Worker lost all six Receipts offered during replacement. | [Record](../worker/single-process-worker.md) |
| 2026-12-21 | Memory | Measure the managed single-process Worker | Declined | Reverted in 57301d8f to restore the managed parent and delivery child. | [Record](../worker/single-worker-stage1.md) |

## On hold

| Date | Category | Title | Decision | Reason | Details |
| --- | --- | --- | --- | --- | --- |
| 2026-12-31 | Latency | Compare Claude and Codex delivery after resuming | On hold | The quiet Claude reopening ranges overlap across three pairs. The earlier shared-load samples remain descriptive. | [Record](../worker/agent-resume-timing-comparison.md) |
| 2026-12-30 | Latency | Measure Message arrival after Claude resumes in another terminal | On hold | One pair measured end-to-end arrival without establishing the order of observation and the SessionStart hook. | [Record](../worker/claude-resume-message-latency.md) |
| 2026-12-30 | Latency | Compare active-turn Message delivery across Codex launch modes | On hold | A profiled embedded resume queued for the next turn. The managed App Server delivered in the original turn at the next model step. | [Record](../worker/codex-active-turn-launch-modes.md) |
| 2026-12-29 | Latency | Measure a pending Task after a Worker replacement | On hold | All six Tasks arrived once. Three took 60.64–60.75 seconds because their earlier recovery check had found no observation, which follows the current recovery schedule. | [Record](../worker/busy-codex-message-timing.md#worker-replacement) |
| 2026-12-28 | Latency | Hold a Codex history reply after an interrupted turn | On hold | The next Message in the same window waited 30.08 seconds in one run while its Task arrived in 0.24 seconds. The earlier build was not compared. | [Record](../worker/busy-codex-message-timing.md#interrupted-turn) |
| 2026-12-28 | Latency | Fan out Messages through one Worker | On hold | All 84 Messages across 18 runs reached their window once on both builds, so concurrent sends did not explain the early notices. | [Record](../worker/busy-codex-message-timing.md#fan-out) |
| 2026-12-28 | Latency | Observe Task cancellation in ordinary agent terminals | On hold | All 11 trials observed one cancellation notice and one next Task to the original conversation. Codex reported abandoned while two native dialogs remained unanswered, then recorded a start for the same notice after the response. | [Record](../worker/cancellation-notice-pty.md) |
| 2026-12-28 | CPU | Profile idle managed Worker CPU after sweep-local PID enumeration | On hold | Removing every measured full PID enumeration would save at most 9.4% of total Worker CPU in the 13-pane run. The profile does not justify a change. | [Record](../worker/idle-worker-cpu-profile.md) |
| 2026-12-27 | CPU | Measure idle managed Worker process enumeration | On hold | Thirteen idle panes triggered 260 full PID enumerations in 45 seconds, using about 59% of parent and child CPU combined. Zero panes triggered none. | [Record](../worker/idle-managed-worker-process-enumeration.md) |
| 2026-12-21 | Latency | Check Codex turn ownership and tool hook cost | On hold | A tool hook needs exclusive delivery ownership and a separate start acknowledgment. | [Record](../worker/codex-owned-turn.md) |
| 2026-12-21 | Latency | Measure Worker delivery, seating, and return paths | On hold | Quiet Herdr reconciliation and the Message notice scan account for the longest observed waits. | [Record](../worker/end-to-end-wait-survey.md) |
| 2026-12-21 | Memory | Dedicated App Server comparison | On hold | Dedicated listeners isolated failures and preserved same-turn steer, at a cost of 402.836–422.444 MiB in the 28-window fixture. | [Record](../worker/historical-native-window-delivery.md#dedicated-app-server-comparison) |
| 2026-12-21 | Latency | Embedded hook and shared seat | On hold | PostToolUse local pull changed the body role and left lost replies unsettled. Shared Codex saved memory in the fixture but did not establish seat authority. | [Record](../worker/historical-native-window-delivery.md#embedded-hook-and-shared-seat) |
| 2026-12-21 | Diagnosis | Dedicated route and job control | On hold | The tested local route used a fresh seat after socket replacement. Displayed-thread ambiguity after a switch remained open. | [Record](../worker/historical-native-window-delivery.md#dedicated-route-and-job-control) |
| 2026-12-21 | Latency | Displayed title and TUI relay | On hold | A title tracked sampled switches but displayed shortened data. A relay could start an undisplayed temporary thread. Neither established the delivery target. | [Record](../worker/historical-native-window-delivery.md#displayed-title-and-tui-relay) |
| 2026-12-21 | Memory | Resident Worker and idle runtime | On hold | The idle runtime knobs saved little resident memory. Removing the supervising process saved more in a different trial with different replacement behavior. | [Record](../worker/historical-worker-memory-and-replacement.md#resident-worker-and-idle-runtime) |
| 2026-12-21 | Latency | Same-PID exec replacement | On hold | Unix fault trials preserved synthetic Receipts, but at least one matched candidate arm exceeded the A/A pickup envelope for each Delivery kind. The current Worker uses the managed replacement path. | [Record](../worker/historical-worker-memory-and-replacement.md#same-pid-exec-replacement) |
| 2026-12-21 | Memory | Single-process startup footprint | On hold | The earlier candidate reduced startup RSS. The process layout decision has since been superseded by managed replacement for continuity. | [Record](../worker/historical-worker-memory-and-replacement.md#single-process-startup-footprint) |
| 2026-12-21 | Latency | Transfer Worker Receipt intake through a same-PID exec | On hold | Both Unix systems preserved all queued hooks during a 300 ms pause. Candidate exit lost all six pending Receipts on each system. | [Record](../worker/in-place-worker-exec.md) |
| 2026-12-20 | Latency | Compare Codex attention during an active turn | On hold | The protocol probe does not establish a safe production handoff. | [Record](../worker/codex-active-turn-attention.md) |
| 2026-12-20 | Diagnosis | Attribute stock Codex first-delivery timeouts | On hold | A Begin writer wait, reobservation, and App Server setup each reproduced confirmed non-submission. Operational attribution remains open. | [Record](../worker/stock-codex-first-delivery-timeout.md#preregistration) |
| 2026-12-18 | Diagnosis | Observe steady-state Member read deadlines | On hold | No Team show probe timed out. The Member seat lacked permission to sample successful Team Directory reads. | [Record](../worker/managed-reconnect-stages.md#steady-state-read-probes) |
| 2026-12-16 | Latency | Measure Codex native queue pickup in an idle standalone session | On hold | Direct-owner and per-pane rehearsals reproduced faster pickup. Matched polling phases and end-to-end Worker acceptance remain open. | [Record](../worker/codex-native-queue-pickup.md#preregistration) |
| 2026-12-16 | Latency | Compare Codex external queue pickup with direct App Server submission | On hold | Direct submission avoids the queue poll. Shared App Server execution inherits the daemon's pane environment and can break seated commands. | [Record](../worker/codex-native-queue-pickup.md#shared-app-server-preregistration) |
| 2026-12-16 | Latency | Measure one Codex App Server per Herdr pane | On hold | Dedicated owners preserve the pane environment and direct queue pickup, with an extra process, higher RSS, and launch and cleanup responsibilities per pane. | [Record](../worker/codex-native-queue-pickup.md#per-pane-app-server-preregistration) |
| 2026-12-15 | Diagnosis | Attribute managed Worker PATH lookups during native delivery | On hold | The Codex route searches the saved PATH once per attempt and may search again inside launcher scripts. Herdr and the Claude socket route do not use executable lookup. | [Record](../worker/managed-worker-path-lookup.md) |
| 2026-12-14 | Latency | Verify cancellation notice attention during native provider waits | On hold | Both private provider authentication checks report unauthenticated; no attention samples have run. | [Record](../worker/cancellation-notice-attention.md) |
| 2026-12-14 | Diagnosis | Diagnose stderr pipe backpressure | On hold | The mechanism was observed in a small probe. It gives no production frequency or measured effect of the shipped change. | [Record](../worker/diagnostic-pipe-backpressure.md#preregistration) |
| 2026-12-12 | Diagnosis | Measure the installed Codex Receipt hook deadline margin | On hold | Measure startup through exit under a missing or unresponsive Worker before changing the hook deadline or diagnostic lifecycle. | [Record](../decisions/measure-codex-receipt-hook-deadline-margin.md#trial-record) |
| 2026-12-12 | Diagnosis | Use the connected Worker deadline for Delivery recovery | On hold | A Worker override can diverge from the recovery estimate. Define how to share the effective budget and bound the wait before changing behavior. | [Record](../decisions/use-worker-deadline-for-delivery-recovery.md#trial-record) |

## Stopped

| Date | Category | Title | Decision | Reason | Details |
| --- | --- | --- | --- | --- | --- |
| 2026-12-20 | Latency | Establish the active-turn observation fixture | Stopped | Early runs stopped on process discovery, a failed trace assertion, or missing TUI observer notifications. | [Record](../worker/codex-active-turn-attention.md#preliminary-attempts) |
| 2026-12-17 | Latency | Attempt a raw stdio proxy probe against the Codex control socket | Stopped | No response arrived before the harness deadline because the control socket expects WebSocket framing. | [Record](../worker/codex-store-route-probe.md#stopped-attempt) |

## Unverified

| Date | Category | Title | Decision | Reason | Details |
| --- | --- | --- | --- | --- | --- |
| 2026-12-21 | Diagnosis | Claude background seat | Unverified | The recorded observations distinguish a preserved seat from a provider continuation. Temporary originals were removed, so the observations cannot independently qualify a product change. | [Record](../worker/historical-native-window-delivery.md#claude-background-seat) |

## Revisit conditions

- **Count full process listings behind seated commands on macOS** — Reopen when a safe API can list PIDs alone or by terminal, or when unmanaged Codex or Antigravity windows become common on macOS. Count lists per command first. ([Record](../worker/seated-command-process-enumeration.md))
- **Compare Claude and Codex delivery after resuming** — Capture the Codex close notification on the isolated two-to-one transition and reproduce the Claude wait with the observation and SessionStart order controlled. ([Record](../worker/agent-resume-timing-comparison.md))
- **Measure Message arrival after Claude resumes in another terminal** — Observe the resumed conversation before releasing SessionStart, then compare time from releasing the hook to the first exact Message body in repeated and alternating pairs. ([Record](../worker/claude-resume-message-latency.md))
- **Compare active-turn Message delivery across Codex launch modes** — Repeat the paired resume fixture after an embedded server exposes an authenticated active-turn endpoint, and require the same turn and one input across reply loss. ([Record](../worker/codex-active-turn-launch-modes.md))
- **Reuse the macOS process table for foreground verification** — Reopen after a PID-only enumeration is available through an approved safe API. Compare paired foreground behavior, including a stopped job in a different group on the same TTY. ([Record](../worker/macos-pid-enumeration.md))
- **Measure a pending Task after a Worker replacement** — Repeat the three matched pairs if the recovery check interval changes. ([Record](../worker/busy-codex-message-timing.md#worker-replacement))
- **Hold a Codex history reply after an interrupted turn** — Repeat the interrupted-turn fixture on both builds, with five runs each, before changing the 30-second history budget. ([Record](../worker/busy-codex-message-timing.md#interrupted-turn))
- **Fan out Messages through one Worker** — Repeat the two-, four- and eight-recipient matrix if a responsive window reports an unconfirmed Message. ([Record](../worker/busy-codex-message-timing.md#fan-out))
- **Observe Task cancellation in ordinary agent terminals** — Repeat the same task cancel and one next assignment in a verified native dialog if the notice still reads abandoned after the response, either input is missing or duplicated, or another conversation receives an input. ([Record](../worker/cancellation-notice-pty.md))
- **Profile idle managed Worker CPU after sweep-local PID enumeration** — Repeat the 45-second, 13-pane profile if a count-only change preserving fresh proof reads can credibly remove at least 10% of whole-Worker CPU. ([Record](../worker/idle-worker-cpu-profile.md))
- **Measure idle managed Worker process enumeration** — Prototype parent-owned coalescing only if fresh proof and open, close, and replacement timing are preserved. ([Record](../worker/idle-managed-worker-process-enumeration.md))
- **Check Codex turn ownership and tool hook cost** — Compare no-hook and approved-hook samples with the actual Worker exchange and verify one input across interrupted hooks and queue fallback. ([Record](../worker/codex-owned-turn.md))
- **Measure Worker delivery, seating, and return paths** — Repeat the same SQLite fixture with five or more samples per condition after changing the owning wait. ([Record](../worker/end-to-end-wait-survey.md))
- **Dedicated App Server comparison** — Repeat the 28-window memory and same-turn delivery controls with protected per-window endpoint discovery and tested abnormal launcher exit. ([Record](../worker/historical-native-window-delivery.md#dedicated-app-server-comparison))
- **Embedded hook and shared seat** — Require user-role delivery, verified window and conversation, and a known disposition when the reply is lost. ([Record](../worker/historical-native-window-delivery.md#embedded-hook-and-shared-seat))
- **Dedicated route and job control** — Recheck real normal and dedicated routes on the supported provider release, including stop and resume without moving seat authority. ([Record](../worker/historical-native-window-delivery.md#dedicated-route-and-job-control))
- **Displayed title and TUI relay** — Look for a provider-supported displayed-thread identity and reproduce the switch and background controls before changing delivery. ([Record](../worker/historical-native-window-delivery.md#displayed-title-and-tui-relay))
- **Resident Worker and idle runtime** — Use the same release Worker and real delivery workload when measuring scheduling knobs or process boundaries. ([Record](../worker/historical-worker-memory-and-replacement.md#resident-worker-and-idle-runtime))
- **Same-PID exec replacement** — Revisit only with matched native acceptance across platforms and no pickup regression. ([Record](../worker/historical-worker-memory-and-replacement.md#same-pid-exec-replacement))
- **Single-process startup footprint** — Measure a size reduction only against a layout with equivalent restart, delivery, and Receipt behavior. ([Record](../worker/historical-worker-memory-and-replacement.md#single-process-startup-footprint))
- **Transfer Worker Receipt intake through a same-PID exec** — A real Worker preserves validated intake and direct delivery reconciliation through both successful replacement and a candidate crash. ([Record](../worker/in-place-worker-exec.md))
- **Compare managed and single-process Workers** — A candidate can accept and durably acknowledge new Receipts inside the existing hook deadline throughout an update, including candidate failure. ([Record](../worker/single-process-worker.md))
- **Measure the managed single-process Worker** — A same-PID replacement preserves validated Receipt intake on success and on candidate failure. ([Record](../worker/single-worker-stage1.md))
- **Compare Codex attention during an active turn** — Repeat paired queue and steer trials on the same shared daemon and verify the Worker and receipt path with an explicit ordering policy. ([Record](../worker/codex-active-turn-attention.md))
- **Establish the active-turn observation fixture** — Repeat the same gated tool and response fixture with confirmed thread history before measuring input visibility. ([Record](../worker/codex-active-turn-attention.md#preliminary-attempts))
- **Attribute stock Codex first-delivery timeouts** — Correlate the original Delivery with bounded stage diagnostics before changing the permit or route. ([Record](../worker/stock-codex-first-delivery-timeout.md#preregistration))
- **Observe steady-state Member read deadlines** — Run the same three Team Directory probes for two minutes from an authorized coordinator seat outside a replacement window. ([Record](../worker/managed-reconnect-stages.md#steady-state-read-probes))
- **Attempt a raw stdio proxy probe against the Codex control socket** — Repeat only if a Codex release exposes a documented newline-framed Unix control endpoint. ([Record](../worker/codex-store-route-probe.md#stopped-attempt))
- **Measure Codex native queue pickup in an idle standalone session** — Repeat external and same-owner sends at matched polling phases, then validate one turn and one genuine Worker Receipt per enqueue. ([Record](../worker/codex-native-queue-pickup.md#preregistration))
- **Compare Codex external queue pickup with direct App Server submission** — Verify window-specific seat context and Receipt handling on the actual Herdr setup before an opt-in trial. ([Record](../worker/codex-native-queue-pickup.md#shared-app-server-preregistration))
- **Measure one Codex App Server per Herdr pane** — Compare a supervised launcher with native Codex queue polling improvements, including real Worker Receipt validation and terminal recovery. ([Record](../worker/codex-native-queue-pickup.md#per-pane-app-server-preregistration))
- **Attribute managed Worker PATH lookups during native delivery** — On a disposable macOS Worker compare the same native binary and interpreter launcher with and without the suspect PATH entries, counting misses and timing offer-to-native input and visible turn start separately. ([Record](../worker/managed-worker-path-lookup.md))
- **Verify cancellation notice attention during native provider waits** — Use private authenticated Codex and Claude Code sessions on the pinned baseline to run the registered idle, active, question-wait and permission-wait matrix without touching existing sessions. ([Record](../worker/cancellation-notice-attention.md))
- **Diagnose stderr pipe backpressure** — Repeat with a pinned Worker, a synthetic saturated sink and matching A/A and A/B conditions to measure transport impact. ([Record](../worker/diagnostic-pipe-backpressure.md#preregistration))
- **Measure the installed Codex Receipt hook deadline margin** — Measure startup through exit for the installed hook with a missing or unresponsive Worker before changing the deadline. ([Record](../decisions/measure-codex-receipt-hook-deadline-margin.md#trial-record))
- **Use the connected Worker deadline for Delivery recovery** — Exercise a nondefault Worker deadline on both supported databases. Measure the wait before advancing past a stalled offer, including reconnects and input already in progress. ([Record](../decisions/use-worker-deadline-for-delivery-recovery.md#trial-record))
