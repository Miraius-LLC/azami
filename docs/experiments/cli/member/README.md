# Member CLI experiments

[CLI experiments](../README.md) · [Merged release command timings](../startup/cli-cutover-coverage.md#merged-release-baseline)

## Installed CLI baseline

[Measurement conditions and coverage](../startup/command-latency-baseline.md#results) · [Thresholds and count scope](../README.md)

| Command | Cohort | Warm p50 / p95 (ms) | Server connections | Server RPCs |
| --- | --- | ---: | ---: | ---: |
| `member list` | Live Member | 19.472 / 129.706 🟡 | 1 | 2 |
| `member show` | Live Member | 17.915 / 124.960 🟡 | 1 | 2 |
| `member add` | SQLite | 17.733 / 27.131 | 4 | 9 |
| `member add` | PostgreSQL 19 | 67.253 / 135.972 🟡 | 4 | 9 |
| `member delete` | SQLite | 15.850 / 22.469 | 4 | 9 |
| `member delete` | PostgreSQL 19 | 56.435 / 132.837 🟡 | 4 | 9 |
| `member move` | SQLite | 15.746 / 22.953 | 4 | 9 |
| `member move` | PostgreSQL 19 | 58.064 / 229.679 🟡 | 4 | 9 |
| `member rebind` (preview) | SQLite | 9.691 / 10.630 | — | — |
| `member rebind` (preview) | PostgreSQL 19 | 21.838 / 32.401 | — | — |

## Earlier records

| Operation | p50 / p95 (ms) | RPCs | Adopted change |
| --- | ---: | ---: | --- |
| Member list, routine HTTPS fixture | 10.42 / 11.64 | 2 for seated list | TCP_NODELAY: 51.21 / 52.66 → 10.42 / 11.64 ms. [HTTPS reads](../startup/tcp-nodelay-routine-reads.md#results) |
| Member show, routine HTTPS fixture | 11.09 / 13.49 | 2 in the census | TCP_NODELAY: 92.66 / 94.71 → 11.09 / 13.49 ms. [HTTPS reads](../startup/tcp-nodelay-routine-reads.md#results) |
| Member list with an explicit Team, seated loopback | 10.110 / Not measured | 7 → 2 | Shared Formation entry: 3 → 1 connections and 15.548 → 10.110 ms median. [Seated lists](../team/seated-list-entry.md#results) |

The [command census](../startup/all-commands-census.md#results) also records
Member add, move, and delete. It reports medians and observed maxima.

## PostgreSQL exchanges

[PostgreSQL 19 command census](../postgres-command-round-trips.md#results) covers these forms.

| Command | PostgreSQL exchanges per invocation |
| --- | ---: |
| `member show` | 20–22 |
| `member list` | 12 |
| `member add` | 108–111 |
| `member delete` | 86–88 |
| `member move` | 86–92 |

[The seated change comparison](seated-seating-entry.md#results) measures
add, move, and delete after switching to shared Prepare and Execute.
