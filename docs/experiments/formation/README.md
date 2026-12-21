# Formation experiments

Experiments for `domain/formation` and verification across Formation components.

[Experiment guide](../README.md) · [Improvements index](../improvements/README.md)

## Records

- [Cross-machine Formation delivery latency](cross-machine-delivery-latency.md)
- [Live Formation with server replacement](live-formation-with-server-replacement.md)
- [Release latency survey](release-latency-p2.md)
- [Run lifecycle replay on one host](run-lifecycle-replay.md)
- [Single-host acceptance timings](single-host-acceptance-timings.md)
- [Formation acceptance protocol](single-host-acceptance.md)

## Raw samples

- [release-latency-p2-samples.csv](release-latency-p2-samples.csv)

<!-- Generated topic decisions -->

## Adopted

| Date | Category | Title | Decision | Reason | Details |
| --- | --- | --- | --- | --- | --- |
| 2026-12-21 | Diagnosis | Count cancellation notice assembly during Task history reads | Adopted | Both full-history reads built one summary list instead of three, with the same fixture assertions. | [Record](../formation/task-list-cancellation-notice-lookups.md) |

## Declined

| Date | Category | Title | Decision | Reason | Details |
| --- | --- | --- | --- | --- | --- |
| 2026-12-12 | Latency | Change the database or Delivery path for v0.0.2 | Declined | The paired results do not establish a user-visible benefit from changing the database or Delivery path for v0.0.2. | [Record](../decisions/retain-v002-database-and-delivery-behavior.md#trial-record) |

## On hold

| Date | Category | Title | Decision | Reason | Details |
| --- | --- | --- | --- | --- | --- |
| 2026-12-20 | Latency | Direct Message delivery to live agent windows | On hold | Both live providers received the full payload in a single-host acceptance run. There is no paired timing baseline. | [Record](../formation/direct-delivery-live-windows.md) |
| 2026-12-14 | Latency | Preregister Codex Delivery timing by stage | On hold | A logged-in disposable Codex session and a reviewed fixture are pending. Decide on production instrumentation after attribution and overhead checks. | [Record](../decisions/defer-codex-delivery-stage-measurement.md#codex-stage-preregistration) |
| 2026-12-12 | Diagnosis | Defer Codex Delivery stage measurement to v0.0.3 | On hold | Measure session observation, queueing, and Receipt handling separately in the v0.0.3 follow-up before choosing an optimization. | [Record](../decisions/defer-codex-delivery-stage-measurement.md#trial-record) |
| 2026-12-12 | Latency | Timer and backend readiness preflight | On hold | The timer and listener were usable for the measurement; these switch observations cannot establish a latency improvement. | [Record](../formation/cross-machine-delivery-latency.md#trial-timer-readiness) |
| 2026-12-12 | Latency | Live Formation replacement timing | On hold | The Ledger and connection evidence verify continuity. Timing covers deployment and backup and does not establish a comparative speedup. | [Record](../formation/live-formation-with-server-replacement.md#trial-live-replacement) |
| 2026-12-12 | Latency | Live Report retry timing | On hold | The initial submission returned Unavailable during outage. This trial does not observe a lost reply after a committed Report or compare recovery latency. | [Record](../formation/live-formation-with-server-replacement.md#trial-live-report-retry) |
| 2026-12-12 | Latency | CLI and lifecycle baseline | On hold | Reference timings identify startup, snapshot and reconnect boundaries. The busy forwarded DB and the excluded seating failure limit attribution. | [Record](../formation/release-latency-p2.md#trial-cli-lifecycle) |
| 2026-12-12 | Latency | Offer, spool ACK and Receipt recovery baseline | On hold | The synthetic provider does not include native prompt handling. Recovery readback includes 25 ms polling and cannot establish online Receipt commit latency. | [Record](../formation/release-latency-p2.md#trial-offer-and-recovery) |

## Stopped

| Date | Category | Title | Decision | Reason | Details |
| --- | --- | --- | --- | --- | --- |
| 2026-12-12 | Latency | Codex PostgreSQL warm-up with default Worker credentials | Stopped | The warm-up used the default Worker credential directory and failed authentication before samples entered the timed cohort. | [Record](../formation/cross-machine-delivery-latency.md#trial-codex-authentication-warm-up) |
| 2026-12-12 | Latency | Codex PostgreSQL warm-up with an unexpected Report | Stopped | The agent attempted its own Report after the hook Receipt. The trial timed out before the expected reply. | [Record](../formation/cross-machine-delivery-latency.md#trial-codex-report-warm-up) |
| 2026-12-12 | Latency | SQLite survey warm-up with incomplete hook arguments | Stopped | The installed hook argument assertion stopped the fixture before the sequence completed. | [Record](../formation/release-latency-p2.md#cli-and-service-lifecycle) |
| 2026-12-12 | Latency | SQLite survey warm-up with mismatched status marker | Stopped | The expected Member name was absent from the status representation, so the warm-up did not complete. | [Record](../formation/release-latency-p2.md#cli-and-service-lifecycle) |

## Unmeasurable

| Date | Category | Title | Decision | Reason | Details |
| --- | --- | --- | --- | --- | --- |
| 2026-12-12 | Latency | PostgreSQL release survey seating trial without observations | Unmeasurable | The Worker connection event arrived before the fixture could resolve the seating labels, so the full trial did not complete. | [Record](../formation/release-latency-p2.md#trial-postgresql-seating) |

## Revisit conditions

- **Direct Message delivery to live agent windows** — Before comparing speed, preregister a threshold and matched A/A and A/B runs using the same providers, payload, and acceptance-to-input boundary. ([Record](../formation/direct-delivery-live-windows.md))
- **Preregister Codex Delivery timing by stage** — On the pinned disposable topology, run A/A and probe-off/on pairs through task create. Require matching Delivery evidence and uncertainty below the registered limits before attributing latency. ([Record](../decisions/defer-codex-delivery-stage-measurement.md#codex-stage-preregistration))
- **Defer Codex Delivery stage measurement to v0.0.3** — Use the fixed Codex Assignment and live route. Instrument session observation, admission, queue, turn start, hook and durable Receipt on matching monotonic boundaries. Run marker-on versus marker-off controls and record A/A; preserve one submission and one Receipt. Apply the native p95 budgets to the offer-to-adapter and dispatch-to-evidenced-turn-start boundaries only. ([Record](../decisions/defer-codex-delivery-stage-measurement.md#trial-record))
- **Change the database or Delivery path for v0.0.2** — Repeat the fixed Assignment, warm routes, CLI and Ledger boundaries, preserving one input and one Receipt. Require the paired gain to exceed same-backend A/A on both backends with the same outcome and clock bounds. Use matching database placement before attributing a gain to the database engine. ([Record](../decisions/retain-v002-database-and-delivery-behavior.md#trial-record))
- **Timer and backend readiness preflight** — For a switch-latency decision, preregister a readiness budget, use the same VM/listener and disposable Ledgers, and compare repeated stop-to-readiness samples against same-backend A/A while verifying Worker reconnect and saved outcomes. ([Record](../formation/cross-machine-delivery-latency.md#trial-timer-readiness))
- **Codex PostgreSQL warm-up with default Worker credentials** — Use the pinned CLI wrapper and the paired Worker credential directory. Verify authentication and the Delivery fixture before the timed run. ([Record](../formation/cross-machine-delivery-latency.md#trial-codex-authentication-warm-up))
- **Codex PostgreSQL warm-up with an unexpected Report** — Reuse the fixed Assignment body and route. Have the agent reply in chat and leave Report submission to the harness. Require the expected outcome before accepting timed samples. ([Record](../formation/cross-machine-delivery-latency.md#trial-codex-report-warm-up))
- **Live Formation replacement timing** — Repeat the same live Run inputs with a matched backup, stop-to-readiness and reconnect probes. Preregister the timing budget and A/A spread before comparing variants, and require unchanged Ledger evidence and automatic reconnect. ([Record](../formation/live-formation-with-server-replacement.md#trial-live-replacement))
- **Live Report retry timing** — Use the same seated identity path, stdin body and command ID with a fixed deadline. Measure from the client on a monotonic clock and separate pre-commit Unavailable from a lost post-commit reply. Preregister the latency threshold and require one durable Report in each arm. ([Record](../formation/live-formation-with-server-replacement.md#trial-live-report-retry))
- **CLI and lifecycle baseline** — Use the same CLI arguments and fixture under local SQLite and local PostgreSQL. For reconnect, member setup and startup, select the corresponding boundaries in Improvement candidates; preregister the minimum worthwhile latency gain before applying a change and require it to exceed A/A with equivalent outcomes. ([Record](../formation/release-latency-p2.md#trial-cli-lifecycle))
- **Offer, spool ACK and Receipt recovery baseline** — Use the same offer/ACK/replay fixtures for comparisons. Measure native Delivery separately on the same fixed body and route, against matching p95 budgets. For recovery, preregister the gain threshold before testing; verify one input and one persisted Receipt. ([Record](../formation/release-latency-p2.md#trial-offer-and-recovery))
- **SQLite survey warm-up with incomplete hook arguments** — Use the complete installed hook arguments and require the expected result markers before timed sampling. ([Record](../formation/release-latency-p2.md#cli-and-service-lifecycle))
- **SQLite survey warm-up with mismatched status marker** — Use the documented status representation and verify the selected Member and Run markers before timed sampling. ([Record](../formation/release-latency-p2.md#cli-and-service-lifecycle))
