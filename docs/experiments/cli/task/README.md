# Task CLI experiments

[CLI experiments](../README.md)

## Installed CLI baseline

[Measurement conditions and coverage](../startup/command-latency-baseline.md#results) · [Thresholds and count scope](../README.md)

| Command | Cohort | Warm p50 / p95 (ms) | Server connections | Server RPCs |
| --- | --- | ---: | ---: | ---: |
| `task list` | Live Member | 17.501 / 235.333 🟡 | 1 | 2 |
| `task read` | Live Member | 22.838 / 126.462 🟡 | 1 | 2 |
| `task wait` (existing Result) | Live Member | 143.726 / 560.403 🔴 | 1 | 4 |
| `task wait` (deliberate 1 s timeout, exit 7) | Live Member | 1009.380 / 1013.662 🔴 | 1 | 4 |
| `task create` | SQLite | 10.459 / 14.409 | 1 | 2 |
| `task create` | PostgreSQL 19 | 24.416 / 101.464 🟡 | 1 | 2 |
| `task close` | SQLite | 9.368 / 21.502 | 1 | 2 |
| `task close` | PostgreSQL 19 | 23.784 / 59.078 | — | — |
| `task cancel` | SQLite | 9.688 / 24.287 | 1 | 2 |
| `task cancel` | PostgreSQL 19 | 25.546 / 66.126 | — | — |
| `task write` (Progress) | SQLite | 9.258 / 16.294 | 1 | 2 |
| `task write` (Progress) | PostgreSQL 19 | 23.777 / 120.754 🟡 | 1 | 2 |
| `task write` (Result) | SQLite | 10.150 / 16.991 | — | — |
| `task write` (Result) | PostgreSQL 19 | 25.114 / 98.273 | — | — |

The timeout trace completed four RPCs and canceled an additional held
request at the deliberate deadline. The existing-Result count comes from
the [paired wait trace](../startup/command-latency-baseline.md#existing-result-wait-phase-diagnosis).

## Earlier records

| Operation | p50 / p95 (ms) | RPCs | Adopted change |
| --- | ---: | ---: | --- |
| Task list, routine HTTPS fixture | 10.60 / 12.87 | 2 in the census | TCP_NODELAY: 51.42 / 54.09 → 10.60 / 12.87 ms. [HTTPS reads](../startup/tcp-nodelay-routine-reads.md#results) |
| Task wait, one Task, commit to matching body | 5.9 / 7.7 | 4 for the qualified explicit immediate path | Held read: 5,008.8 / 5,018.7 → 5.9 / 7.7 ms for the timed cohort. [Held-wait timing](held-task-wait-qualification.md#commit-to-body-latency) · [Explicit and targetless counts](open-task-wait-qualification.md) |
| Task close and cancel, seated | Not measured | 7 → 2 | Shared Formation entry: 3 → 1 connections per command. [Task completion](seated-task-completion-entry.md#results) |

- [Task wait backoff](task-wait-backoff.md) records draining pending report pages before idle backoff.
- [Held-wait prototypes](held-task-wait.md) and [targetless wait costs](open-task-wait-cost.md) retain earlier comparisons.
- [Formation hot paths](formation-hot-path-latency.md) and the [command census](../startup/all-commands-census.md#results) cover Task create, read, write, and list at their recorded baselines.

## PostgreSQL exchanges

[PostgreSQL 19 command census](../postgres-command-round-trips.md#results) covers these forms.

| Command | PostgreSQL exchanges per invocation |
| --- | ---: |
| `task create` | 23–24 |
| `task list` | 14–15 |
| `task read` | 23–24 |
| `task write` | 20–22 |
| `task wait, ready Result` | 28–29 |
| `task close` | 22 |
| `task cancel` | 25–31 |
