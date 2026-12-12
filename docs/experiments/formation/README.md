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

## Declined

| Date | Category | Title | Decision | Reason | Details |
| --- | --- | --- | --- | --- | --- |
| 2026-12-12 | Latency | Change the database or Delivery path for v0.0.2 | Declined | The paired results do not establish a user-visible benefit from changing the database or Delivery path for v0.0.2. | [Record](../decisions/retain-v002-database-and-delivery-behavior.md) |

## On hold

| Date | Category | Title | Decision | Reason | Details |
| --- | --- | --- | --- | --- | --- |
| 2026-12-12 | Diagnosis | Defer Codex Delivery stage measurement to v0.0.3 | On hold | Measure session observation, queueing, and Receipt handling separately in the v0.0.3 follow-up before choosing an optimization. | [Record](../decisions/defer-codex-delivery-stage-measurement.md) |

## Revisit conditions

- **Defer Codex Delivery stage measurement to v0.0.3** — Measure session observation, queueing, and Receipt handling independently on a pinned cross-machine Delivery fixture. ([Record](../decisions/defer-codex-delivery-stage-measurement.md))
- **Change the database or Delivery path for v0.0.2** — Not recorded ([Record](../decisions/retain-v002-database-and-delivery-behavior.md))
