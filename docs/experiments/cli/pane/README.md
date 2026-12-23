# Pane CLI experiments

[CLI experiments](../README.md)

## Installed CLI baseline

[Measurement conditions and coverage](../startup/command-latency-baseline.md#results) · [Thresholds and count scope](../README.md)

| Command | Cohort | Warm p50 / p95 (ms) | Server connections | Server RPCs |
| --- | --- | ---: | ---: | ---: |
| `pane list` | Live Member | 15.777 / 123.240 🟡 | 1 | 2 |

## Earlier records

| Operation | p50 / p95 (ms) | RPCs | Adopted change |
| --- | ---: | ---: | --- |
| Pane list, seated loopback | 12.414 / Not measured | 7 → 2 | Shared Formation entry: 3 → 1 connections and 16.030 → 12.414 ms median. [Seated lists](../team/seated-list-entry.md#results) |
| Picker overlay, first populated frame | 201.075 / 370.005 | Not measured | Final overlay trial: 359.884 / 470.383 → 201.075 / 370.005 ms in its local fixture. [Overlay opening](picker-overlay-opening.md#results) |
| Picker staged opening | Not measured | Not measured | First-window range changed from 2,013.0–2,040.0 to 11.0–237.2 ms in the recorded cohorts. Baseline timed out in 4 of 4 openings. Candidate completed the Team view in 4 of 4. [Staged opening](picker-staged-opening.md#results) |

Overlay p95 is the maximum of eight warm A/B observations per variant. Samples: [final](picker-overlay-opening-samples.tsv) ·
[draft](picker-overlay-opening-draft-samples.tsv).

## PostgreSQL exchanges

[PostgreSQL 19 command census](../postgres-command-round-trips.md#results) covers these forms.

| Command | PostgreSQL exchanges per invocation |
| --- | ---: |
| `pane list` | 12–13 |
