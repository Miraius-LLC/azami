# Team CLI experiments

[CLI experiments](../README.md) · [Merged release command timings](../startup/cli-cutover-coverage.md#merged-release-baseline)

## Installed CLI baseline

[Team and Node recheck on the installed build](team-node-latency.md#results) covers the current command forms and PostgreSQL 19 plan reuse.

[Measurement conditions and coverage](../startup/command-latency-baseline.md#results) · [Thresholds and count scope](../README.md)

| Command | Cohort | Warm p50 / p95 (ms) | Server connections | Server RPCs |
| --- | --- | ---: | ---: | ---: |
| `team show` | Live Member | 22.299 / 138.773 🟡 | 1 | 2 |
| `team list` (refusal, exit 6) | Live Member | 23.953 / 136.004 🟡 | 1 | 2 |
| `team list` (Operator) | SQLite TLS | 11.189 / 11.900 | — | — |
| `team list` (Operator) | PostgreSQL 19 TLS | 16.990 / 23.448 | — | — |
| `team list` (Operator, loopback) | SQLite | 8.401 / 8.985 | 1 | 2 |
| `team list` (Operator, loopback) | PostgreSQL 19 | 12.628 / 16.231 | — | — |
| `team create` | SQLite | 10.121 / 19.963 | — | — |
| `team create` | PostgreSQL 19 | 32.692 / 65.770 | — | — |
| `team rename` | SQLite | 9.435 / 11.424 | 1 | 2 |
| `team rename` | PostgreSQL 19 | 17.554 / 25.145 | — | — |
| `team close` (no subscription) | SQLite | 5014.677 / 5021.233 🔴 | 1 | 2 |
| `team close` (no subscription) | PostgreSQL 19 | 5043.686 / 5109.525 🔴 | 1 | 2 |
| `team close` (confirmed receipt) | SQLite | 116.727 / 118.530 🟡 | 1 | 2 |
| `team close` (confirmed receipt) | PostgreSQL 19 | 160.719 / 211.420 🟡 | 1 | 2 |

The no-subscription rows record the measured pre-R27 behavior. The
subscribed rows include waiting for the notice receipt. The
[Server experiment](../../server/team-close-notice-wait.md#postgresql-19-reconnect-results)
records the R27 candidate separately, including Worker reconnects.

## Receipt-driven Team close

In the [paired PostgreSQL 19 trial](team-close-receipt-signal.md#results),
the confirmed-receipt p50 / p95 moved from 172.042 / 186.640 to
121.632 / 128.948 ms, with 61 median SQL exchanges. An unconfirmed or
disconnected recipient still waited about five seconds, while median SQL
exchanges fell from 152 to 60 per EndRun.

## Earlier records

| Operation | p50 / p95 (ms) | RPCs | Adopted change |
| --- | ---: | ---: | --- |
| Team list, routine HTTPS fixture | 10.76 / 12.97 | 2 for seated list | TCP_NODELAY: 51.59 / 54.98 → 10.76 / 12.97 ms. [HTTPS reads](../startup/tcp-nodelay-routine-reads.md#results) |
| Team list, seated loopback | 10.670 / Not measured | 7 → 2 | Shared Formation entry: 3 → 1 connections and 15.310 → 10.670 ms median. [Seated lists](seated-list-entry.md#results) |
| Team rename and close, seated | Not measured | 7 → 2 | Shared Formation entry: 3 → 1 connections for each command on both backends. [Team mutations](seated-team-mutation-entry.md#results) |

The [command census](../startup/all-commands-census.md#results) includes
Team create, show, rename, and close. Its tail column is the observed maximum.

## PostgreSQL exchanges

[PostgreSQL 19 command census](../postgres-command-round-trips.md#results) covers these forms.

| Command | PostgreSQL exchanges per invocation |
| --- | ---: |
| `team create` | 47–55 |
| `team list` | 12–13 |
| `team show` | 15–16 |
| `team rename` | 20–25 |
| `team close, one unconfirmed notice` | 445–466 |
