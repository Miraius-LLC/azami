# Message CLI experiments

[CLI experiments](../README.md)

## Installed CLI baseline

[Measurement conditions and coverage](../startup/command-latency-baseline.md#results) · [Thresholds and count scope](../README.md)

| Command | Cohort | Warm p50 / p95 (ms) | Server connections | Server RPCs |
| --- | --- | ---: | ---: | ---: |
| `message list --sent` | Live Member | 17.503 / 128.758 🟡 | 1 | 2 |
| `message read` | Live Member | 18.468 / 133.357 🟡 | 1 | 2 |
| `message write` (Member recipient) | SQLite | 10.595 / 25.867 | 1 | 2 |
| `message write` (Member recipient) | PostgreSQL 19 | 34.981 / 80.318 | — | — |

## Earlier records

| Operation | p50 / p95 (ms) | RPCs | Adopted change |
| --- | ---: | ---: | --- |
| Message list, deployed client crossover | 29 / Not measured | Not measured | TCP_NODELAY crossover: 122 → 29 ms p50 and 543 → 396 ms p90. [Deployed crossover](../startup/tcp-nodelay-routine-reads.md#deployed-cli-comparison) |
| Coordinator announcement | Not measured | 2 on 1 connection | Shared Formation entry qualified on both backends. [Announcement counts](coordinator-announcement-entry.md#results) |

[Formation hot paths](../task/formation-hot-path-latency.md#one-successful-invocation)
and the [command census](../startup/all-commands-census.md#results) record
earlier Message read and write timings and request counts.

[Write timeouts at the shared deadline](message-write-outcome-boundaries.md#results)
records held PostgreSQL writer locks and delayed Herdr and TLS replies.

## PostgreSQL exchanges

[PostgreSQL 19 command census](../postgres-command-round-trips.md#results) covers these forms.
[Placement Event lookups](write-placement-events.md#results) measure
the candidate peer write at 45 PostgreSQL exchanges.
The [read snapshot comparison](../read-path-snapshots.md#results) measures
the current `message list` with one fewer placement Event SELECT in Prepare.

| Command | PostgreSQL exchanges per invocation |
| --- | ---: |
| `message write` | 49–64 |
| `message read` | 15–18 |
| `message list --sent` | 16–18 |
