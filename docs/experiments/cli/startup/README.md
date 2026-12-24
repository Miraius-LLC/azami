# Startup CLI experiments

[CLI experiments](../README.md)

## Installed CLI baseline

[Measurement conditions and coverage](command-latency-baseline.md#results) · [Thresholds and count scope](../README.md)

| Command | Cohort | Warm p50 / p95 (ms) | Server connections | Server RPCs |
| --- | --- | ---: | ---: | ---: |
| `azami help` | Local | 6.569 / 7.681 | 0 | 0 |
| `azami --version` | Local | 5.634 / 6.862 | 0 | 0 |
| `azami setup --help` | Local | 6.166 / 7.739 | 0 | 0 |
| `azami setup` (noninteractive) | Local | 47.957 / 65.879 | — | — |

## CLI cutover coverage

[Cutover command timings](cli-cutover-coverage.md) record the pinned
release, PostgreSQL startup and 31 isolated command timings.

## Write and setup latency

[The write and setup baseline](writes-latency.md) records the remaining
service-manager costs and the isolated command timings.

## PostgreSQL exchange baseline

[PostgreSQL round trips by CLI command](../postgres-command-round-trips.md#results)
records SQL statements, explicit transactions, PostgreSQL exchanges,
Server connections, and RPCs for the measured command forms.

## Earlier records

- [Seated reads through the managed Worker](managed-caller-read-latency.md#decision) records the declined Worker relay and environment-ID approaches, the timed request breakdown, and the live socket fix that preserved the caller checks.

| Operation | p50 / p95 (ms) | RPCs | Adopted change |
| --- | ---: | ---: | --- |
| Help, English | 5.129 / 10.218 | 0 | Before Tokio startup: 6.284 / 10.664 → 5.129 / 10.218 ms. [Runtime startup](cli-runtime-startup.md#stage-1-results) |
| Version, English | 3.842 / 6.357 | 0 | Before Tokio startup: 6.603 / 12.627 → 3.842 / 6.357 ms. [Runtime startup](cli-runtime-startup.md#stage-1-results) |

- [CLI presentation startup](cli-presentation-startup.md) and its [raw samples](cli-presentation-startup-samples.csv) cover the shared message catalog.
- [CLI runtime startup](cli-runtime-startup.md#trial-single-worker) records a single Tokio worker for short-lived commands. The adopted trial found median paired instruction reductions of 5.45% for config and 5.67% for status.
- [Command census](all-commands-census.md#results) covers remote calls across command families.
- [TCP_NODELAY on routine HTTPS reads](tcp-nodelay-routine-reads.md#results) records the shared transport change and its per-command comparisons.
- [Help discovery trial](help-discovery-trial.md) records the navigation pilot.
