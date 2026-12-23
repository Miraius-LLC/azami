# Worker CLI experiments

[CLI experiments](../README.md) · [Merged release command timings](../startup/cli-cutover-coverage.md#merged-release-baseline)

## Installed CLI baseline

[Measurement conditions and coverage](../startup/command-latency-baseline.md#results) · [Thresholds and count scope](../README.md)

| Command | Cohort | Warm p50 / p95 (ms) | Server connections | Server RPCs |
| --- | --- | ---: | ---: | ---: |
| `worker status` | Managed Worker | 490.585 / 765.514 🔴 | 0 | 0 |
| `worker start` (to authenticated Node) | SQLite | 32.584 / 33.094 | — | — |
| `worker start` (to authenticated Node) | PostgreSQL 19 | 33.661 / 34.727 | — | — |
| `worker recover` | SQLite | 15.196 / 21.825 | — | — |
| `worker recover` | PostgreSQL 19 | 20.626 / 29.424 | — | — |
| `worker revoke` | SQLite | 9.217 / 11.070 | — | — |
| `worker revoke` | PostgreSQL 19 | 15.516 / 19.256 | — | — |
| `worker forget` | Local | 8.061 / 17.415 | — | — |
| `worker trust-import` | Local | 17.597 / 43.245 | — | — |

The [status trace](../startup/command-latency-baseline.md#cases-at-or-above-500-ms)
separately measures local adapter and service probes. The
[Worker-backed status trial](worker-status-latency.md#worker-backed-status-results)
measured a warm p50 of 20.402 ms and p95 of 21.790 ms on an isolated
managed Worker with an enabled adapter. The two control p95 values were
130.027 and 130.520 ms. All arms made zero Server calls. The
[ownership follow-up](worker-status-latency.md#ownership-follow-up)
restores detailed launchd inspection. The measured result with that
inspection is 69.507 ms p50 and 76.541 ms p95.

## Cutover restart diagnosis

`worker restart` after at least 11 seconds of Ready service had a
297.0 ms median across three isolated macOS diagnostic samples. The
[restart record](../startup/cli-cutover-coverage.md#worker-restart-follow-up)
includes the host load and phase timings.

## Earlier records

| Operation | p50 / p95 (ms) | RPCs | Evidence |
| --- | ---: | ---: | --- |
| Worker pairing | 45.0 / Not measured | 1 | Command census baseline. |
| Worker join | 21.7 / Not measured | 2 | Command census baseline. |
| Worker recover | 16.6 / Not measured | 1 | Command census baseline. |
| Worker revoke | 11.2 / Not measured | 1 | Command census baseline. |

The [command census](../startup/all-commands-census.md#results) reports
observed maxima. For an adopted startup change and its before/after
results, the single-sample portable SHA-256 fixture went from 10.97 to 1.87 s
for copying and hashing, and from a 15 s timeout to 2.18 s for initial
admission. See [Managed Worker startup with software SHA-256](../../worker/managed-startup-sha256.md#results).
