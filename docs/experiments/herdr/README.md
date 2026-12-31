# Herdr experiments

Experiments for the host provider in `plugins/herdr`.

[Experiment guide](../README.md) · [Improvements index](../improvements/README.md)

## Records

- [Codex session identity before seating](codex-session-identity.md)
- [Plugin host provider latency](plugin-host-provider-latency.md)
- [First API request write](first-request-write.md)
- [Picker confirmation latency](picker-confirmation.md)

<!-- Generated topic decisions -->

## Adopted

| Date | Category | Title | Decision | Reason | Details |
| --- | --- | --- | --- | --- | --- |
| 2026-12-30 | Latency | Measure pending delivery after returning to a managed Codex conversation | Adopted | Two seconds reduced the measured wait to 5.24–5.34 seconds and all 20 automatic reconnects retained the draft without a closing-thread refusal. | [Record](../herdr/codex-resume-delivery.md) |
| 2026-12-29 | Latency | Rotate dedicated Codex observation after the shared deadline | Adopted | A single retry for shared-deadline cutoffs lets both windows advance with 100 ms remaining. Cumulative coverage held across all six cells. In the 2 s mixed trial, readiness returned after one missed sweep. | [Record](../herdr/dedicated-codex-refresh-order.md) |
| 2026-12-27 | Latency | Observe visible idle before the first Codex input | Adopted | The idle control became visibly idle, while none of twelve startup trials reported visible idle before or during a confirmation. | [Record](../herdr/codex-first-input-readiness.md) |
| 2026-12-27 | Latency | Use the lookup budget for one selected window | Adopted | Verified delayed Claude and Codex lookups while preserving rejection of a replaced conversation. | [Record](../herdr/selected-window-read-budget.md#lookup-budget) |
| 2026-12-27 | Latency | Reuse qualified Claude evidence in a selected window lookup | Adopted | Removed one redundant Herdr foreground read per verified Claude lookup while preserving the live conversation and event checks. | [Record](../herdr/selected-window-read-cost.md) |
| 2026-12-24 | Latency | Write the first Herdr API request before yielding | Adopted | The live CLI crossover reduced invocations at or above 100 ms from 107 of 300 to zero across five commands. All invocations exited successfully. | [Record](../herdr/first-request-write.md) |
| 2026-12-21 | Latency | Wake Herdr observation after a Claude session start | Adopted | Bounded single-pane reads reduced median publication latency from 4,937.405 ms to 73.454 ms in the matched real-Herdr probe. | [Record](../herdr/pane-creation-notice-gap.md#claude-session-start-signals) |
| 2026-12-15 | Latency | Choose a Herdr observation snapshot cadence | Adopted | Both 30-pane cohorts fit the five-second cadence thresholds. | [Record](../herdr/observation-snapshot-cadence.md) |

## Declined

| Date | Category | Title | Decision | Reason | Details |
| --- | --- | --- | --- | --- | --- |
| 2026-12-29 | Latency | Compare concurrent dedicated Codex probe limits | Declined | With the sustained CPU contention fixture at 45 ms, four probes reduced median ready windows from seven to four. The later churn improvement did not remove this regression. | [Record](../herdr/codex-probe-concurrency.md) |
| 2026-12-27 | Diagnosis | Return an observation error on the short pane deadline | Declined | All six delayed calls still failed, with exit 8 instead of exit 15. | [Record](../herdr/selected-window-read-budget.md#timeout-error) |
| 2026-12-25 | Latency | Compare real Claude startup adoption with early Herdr reconciliation | Declined | The 20 baseline Claude launches had no five-second-scale adoption waits, and all ten stock Codex first inputs produced an ID-bearing notice across the two releases. | [Record](../herdr/claude-initial-adoption.md) |

## On hold

| Date | Category | Title | Decision | Reason | Details |
| --- | --- | --- | --- | --- | --- |
| 2027-01-01 | Latency | Time a renamed Herdr window until Azami lists it | On hold | Herdr 0.9.5 publishes no event for pane.rename, so the new name waits for the five-second reconciliation (median 2,632 ms, maximum 4,834 ms). | [Record](../herdr/pane-rename-notice-gap.md) |
| 2026-12-30 | Latency | Picker startup file reads | On hold | Moving the measured warm local reads after the draw saves at most 0.21 ms at p95 in the tested inputs. | [Record](../herdr/picker-startup-file-reads.md) |
| 2026-12-29 | Diagnosis | Measure lifecycle events within the snapshot budget | On hold | The passive sample had events in 0 of 300 intervals. A separate live projection withdrawal had no recorded trigger. | [Record](../herdr/lifecycle-event-density.md) |
| 2026-12-28 | Latency | Time restored windows returning to the public list | On hold | Three traced restarts listed every window about 12 seconds after Herdr restarted. The stage that used the time is unmeasured, and the delay also occurs on the earlier build. | [Record](../herdr/restart-window-listing-delay.md) |
| 2026-12-27 | Latency | Reread a selected window after an update | On hold | All 12 title-triggered lookups finished within the existing budget. The steady working windows emitted no selected updates during sampling. | [Record](../herdr/selected-window-update-reread.md) |
| 2026-12-25 | Latency | Measure idle Herdr session registration for real agents | On hold | Idle Claude registered by 34 ms after detection, idle Codex had no Herdr ID, and stock first input emitted an ID-bearing notice in both revisions. | [Record](../herdr/idle-agent-session-registration.md) |
| 2026-12-25 | Latency | Compare Picker confirmation for one and five windows | On hold | The isolated comparison measures confirmation through the success frame. Results are descriptive pending a quiet-host comparison. | [Record](../herdr/picker-confirmation.md) |
| 2026-12-21 | Latency | Measure missing Herdr pane observation signals | On hold | Herdr reports pane creation promptly and publishes no event for the tested session identity updates. | [Record](../herdr/pane-creation-notice-gap.md#results) |
| 2026-12-21 | Latency | Time a real Claude launch through Message delivery | On hold | One end-to-end sample delivered in 727.109 ms. A matched control is needed to attribute latency to the startup hint. | [Record](../herdr/pane-creation-notice-gap.md#real-claude-launch-through-message-delivery) |
| 2026-12-16 | Latency | Measure the Codex clear-to-Herdr session observation window | On hold | The stock hook waited for a turn. A verified explicit report updated Herdr before a turn and exercised the Worker fence. A pre-turn producer is pending. | [Record](../herdr/codex-clear-observation-window.md) |
| 2026-12-12 | Wall | Measure the macOS plugin build cost of sysinfo | On hold | The API was selected for correctness. A single build per variant gives no estimate of timing variation. | [Record](../decisions/macos-claude-process-environment.md#dependency-and-build-cost) |
| 2026-12-11 | Latency | Check the macOS code-signature verification budget | On hold | A single successful 12.603 ms check establishes a local reference against the one-second timeout. | [Record](../decisions/macos-claude-process-identity.md#signature-verification-timing) |
| 2026-12-08 | Latency | Provider snapshot and fake guarded handoff baseline | On hold | A fake peer provides a local reference only; it does not measure native input or Worker-to-server transfer. | [Record](../herdr/plugin-host-provider-latency.md#trial-snapshot-and-handoff) |
| 2026-12-08 | Latency | Fixed Worker and provider reference fixtures | On hold | The three boundaries use different fixtures and the earlier provider run had a different load. Neither adding them nor comparing the runs gives a measured improvement. | [Record](../herdr/plugin-host-provider-latency.md#trial-worker-provider-fixtures) |

## Unmeasurable

| Date | Category | Title | Decision | Reason | Details |
| --- | --- | --- | --- | --- | --- |
| 2026-12-27 | Latency | Selected-window measurement before fixture authentication was corrected | Unmeasurable | The fixture used an obsolete credential for the seating view and made no task-list calls. | [Record](../herdr/selected-window-read-budget.md#fixture-setup) |

## Revisit conditions

- **Time a renamed Herdr window until Azami lists it** — Repeat the same trials when Herdr publishes pane.updated for an accepted pane.rename. ([Record](../herdr/pane-rename-notice-gap.md))
- **Picker startup file reads** — Repeat the paired measurement when a supported startup workload crosses the 1 ms p95 budget. ([Record](../herdr/picker-startup-file-reads.md))
- **Compare concurrent dedicated Codex probe limits** — Repeat the matched 16-window sweep under both load patterns after changing scheduling. Require no median readiness loss at 45 ms under either load pattern. ([Record](../herdr/codex-probe-concurrency.md))
- **Measure lifecycle events within the snapshot budget** — Repeat the same six-filter passive sample during active work and compare 300 two-second intervals with the greater-than-10% threshold. ([Record](../herdr/lifecycle-event-density.md))
- **Time restored windows returning to the public list** — Repeat one failing round of the six-window SQLite fixture with 100 ms samples and timestamps at the Worker projection, the coordinator's placement, and Prepare. ([Record](../herdr/restart-window-listing-delay.md))
- **Return an observation error on the short pane deadline** — Revisit the error classification separately if reads that exhaust the entire lookup deadline need better diagnostics. ([Record](../herdr/selected-window-read-budget.md#timeout-error))
- **Reread a selected window after an update** — Repeat the source-specific Worker lookup if a real working-window stream causes the two-second deadline to expire. ([Record](../herdr/selected-window-update-reread.md))
- **Compare real Claude startup adoption with early Herdr reconciliation** — Repeat the comparison when a real Claude ID is observed missing after detection and verify Worker adoption on both revisions. ([Record](../herdr/claude-initial-adoption.md))
- **Measure idle Herdr session registration for real agents** — Measure verified Worker adoption and first Task delivery under the same idle-then-input schedule before changing the budget. ([Record](../herdr/idle-agent-session-registration.md))
- **Compare Picker confirmation for one and five windows** — Repeat the one- and five-window fixture on a quiet host. Collect A/A first and measure the Herdr snapshot count and confirmation wall time before attributing a latency change. ([Record](../herdr/picker-confirmation.md))
- **Measure missing Herdr pane observation signals** — Repeat the same fixture when Herdr publishes pane.updated for an accepted session identity change. ([Record](../herdr/pane-creation-notice-gap.md#results))
- **Time a real Claude launch through Message delivery** — Repeat the same startup-to-delivery fixture with and without the hint, with at least five paired samples and five A/A controls. ([Record](../herdr/pane-creation-notice-gap.md#real-claude-launch-through-message-delivery))
- **Measure the Codex clear-to-Herdr session observation window** — Repeat the paired fixture after an upstream pre-turn identity event is available and test an enqueue after a concurrent switch. ([Record](../herdr/codex-clear-observation-window.md))
- **Measure the macOS plugin build cost of sysinfo** — Repeat the two locked archive variants with matching target and registry state and measure wall time against a preregistered threshold. ([Record](../decisions/macos-claude-process-environment.md#dependency-and-build-cost))
- **Check the macOS code-signature verification budget** — Repeat the same codesign command and child fixture before comparing elapsed times or attributing any effect on Delivery. ([Record](../decisions/macos-claude-process-identity.md#signature-verification-timing))
- **Provider snapshot and fake guarded handoff baseline** — Run the same one-pane subscription or matching fake guard serially under controlled load. Preregister a smallest worthwhile delta for each boundary, collect A/A, and compare a candidate only if pane/acknowledgment checks still pass. ([Record](../herdr/plugin-host-provider-latency.md#trial-snapshot-and-handoff))
- **Fixed Worker and provider reference fixtures** — Repeat each original fixture in isolation; establish its A/A spread and preregister a per-boundary threshold before A/B. For real provider and server behavior, measure separately under Worker latency tasks. ([Record](../herdr/plugin-host-provider-latency.md#trial-worker-provider-fixtures))
