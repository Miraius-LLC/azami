# Server CLI experiments

[CLI experiments](../README.md) · [Merged release command timings](../startup/cli-cutover-coverage.md#merged-release-baseline)

## Installed CLI baseline

[Measurement conditions and coverage](../startup/command-latency-baseline.md#results) · [Thresholds and count scope](../README.md)

| Command | Cohort | Warm p50 / p95 (ms) | Server connections | Server RPCs |
| --- | --- | ---: | ---: | ---: |
| `server check-config` | SQLite | 8.720 / 11.841 | — | — |
| `server check-config` | PostgreSQL 19 | 9.930 / 12.231 | — | — |
| `server check-ready` | SQLite | 9.088 / 12.608 | — | — |
| `server check-ready` | PostgreSQL 19 | 11.434 / 15.081 | — | — |
| `server start` (to Ready) | SQLite | 18.650 / 18.931 | — | — |
| `server start` (to Ready) | PostgreSQL 19 | 39.016 / 42.267 | — | — |
| `server migrate` (fresh Ledger) | SQLite | 12.079 / 19.340 | — | — |
| `server migrate` (fresh Ledger) | PostgreSQL 19 | 44.618 / 68.980 | — | — |
| `server trust-export` | Local | 7.981 / 9.278 | — | — |
| `server admin cancel` | SQLite TLS | 7.786 / 8.286 | — | — |
| `server admin cancel` | PostgreSQL 19 TLS | 13.603 / 24.647 | — | — |
| `server admin client-status` | SQLite TLS | 7.354 / 7.866 | — | — |
| `server admin client-status` | PostgreSQL 19 TLS | 9.544 / 13.207 | — | — |
| `server admin revoke-client` | SQLite TLS | 7.393 / 8.203 | — | — |
| `server admin revoke-client` | PostgreSQL 19 TLS | 11.133 / 15.237 | — | — |
| `server admin revoke-worker` | SQLite TLS | 7.813 / 8.263 | — | — |
| `server admin revoke-worker` | PostgreSQL 19 TLS | 13.012 / 17.540 | — | — |

## Earlier records

| Operation | p50 / p95 (ms) | RPCs | Evidence |
| --- | ---: | ---: | --- |
| Server check-ready | 10.0 / Not measured | 1 | [Command census baseline](../startup/all-commands-census.md#results). Its tail column is the observed maximum. |

No CLI readiness before/after comparison is available in this area. See the
[Server experiments](../../server/README.md) for service-side trials.

## PostgreSQL exchanges

[PostgreSQL 19 command census](../postgres-command-round-trips.md#results) covers these forms.

| Command | PostgreSQL exchanges per invocation |
| --- | ---: |
| `server node list` | 0; rejected by the CLI (exit 2) |
