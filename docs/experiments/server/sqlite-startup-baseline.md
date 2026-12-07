# SQLite server startup baseline

## Question and criteria

A fresh SQLite ledger may delay readiness because startup has to connect,
inspect compatibility, and apply migrations. Measure process launch to the
first loopback HTTP 200 from `/readyz` on a fresh database and a database
migrated before launch. Keep the connection settings, executable, probe
interval, and readiness behavior consistent across those conditions.

Series A used a 5 ms minimum meaningful difference and required the paired
difference to exceed its A/A spread. Series B used a 10% and 2 ms minimum
and required the difference to exceed its A/A spread. The first comparison
in each series used the same workload twice. The fresh and migrated runs
were paired and their order alternated. These are workload comparisons
within one revision and provide no measured optimization speedup.

## Conditions

| Field | Series A | Series B |
| --- | --- | --- |
| Source baseline | `98f5b9d3595d09d77410770a9ee5e25ea8261c48` | `98f5b9d3595d09d77410770a9ee5e25ea8261c48` |
| Executable | Source-equivalent debug artifact from `1e302cb4f561f7c27f3157a07f4b89bce32b403a` | Debug artifact built at the baseline with debug information disabled |
| Machine and tools | Ryzen 9 9955HX, Linux 7.3.6-3-cachyos, x86-64, Rust 1.100.1, ext4 | Same machine, kernel, toolchain, and filesystem |
| Resource conditions | Two logical CPUs, 1-minute load 81.2–82.5 | Default affinity across 32 logical CPUs, load 69.2 just before the startup block |
| Setup | One local process at a time, 1 ms polling | One local process at a time, nominal 1 ms sleep between probes |
| A/A reference | Adjacent migrated launches | Four pairs of fresh launches |

Both series use file-backed SQLite with local, unauthenticated loopback health
requests. Fresh starts use a new database path. Migrated starts use a database
initialized through `azami server migrate`. The server entry point is
`azami server --config <fixture>` with explicit loopback API and health ports
and a disposable SQLite URL. Setup and shutdown are outside the readiness
interval. PostgreSQL and container startup were outside this measurement.

## Measured results

All durations are milliseconds. Percentiles use nearest rank. At these sample
sizes p95 and p99 are the observed maximum. The paired differences below use
the conventional median rather than the lower middle value at even sample sizes.

| Series and interval | n per condition | Fresh p50 / p95 / p99 | Migrated p50 / p95 / p99 |
| --- | ---: | ---: | ---: |
| A, spawn to HTTP 200 | 12 | 121 / 2,654 / 2,654 | 23 / 54 / 54 |
| B, spawn to HTTP 200 | 8 | 73.94 / 126.91 / 126.91 | 19.57 / 26.09 / 26.09 |
| A, migration log to listening log | 12 | 109 / 2,643 / 2,643 | 9 / 19 / 19 |
| B, first observed health response to HTTP 200 | 8 | 57.51 / 97.87 / 97.87 | 3.95 / 7.68 / 7.68 |

The second interval is defined differently in each series. Series A includes
connection, migration, and API bind on the logged path. Series B starts at the
first observed health response, so the observed interval can omit work that
completed before the probe and can be zero when the first response is 200.
Neither interval isolates SQLite execution.

The paired fresh-minus-migrated median to readiness was 93 ms in Series A
and 56.21 ms in Series B. Series A's A/A absolute readiness difference was
6 ms at the median and 35 ms at the maximum. Series B's fresh-file A/A
absolute difference was 26.26 ms at the median and 119.04 ms at the maximum.
All eight Series B fresh launches took longer than their migrated partners.
Series B's median paired difference is below its worst A/A difference. The
two series agree on the direction. The fresh-file tail differs substantially
with scheduling and sample conditions and is unsuitable for a production
budget. All 24 process launches in each series returned 200 and shut down.
Series B's count includes eight A/A launches in four fresh-file pairs.
The table covers the 16 separate fresh-versus-migrated launches.

### Separate migration check

In 18 additional Series B trials, the storage adapter connected to a
new SQLite file and ran the explicit migration path. Connection p50/p95/p99
was 3.40/14.40/14.40 ms. Migration p50/p95/p99 was
98.88/2,290.28/2,290.28 ms. This is a separate workload on the shared
host. It excludes process launch, API bind, and HTTP polling and uses
the explicit migration mode. It cannot be subtracted from the startup
measurement to isolate other costs.

## Decision

Hold startup changes pending a quieter reproduction. A low-effort next step
is to time the existing connection, migration, and API bind spans separately.
The measured gap when a database already exists is evidence for investigating
first-start costs. The effect of any change to startup is still an estimate.
Preserve the migration lock and compatibility checks and keep readiness gated
until migration succeeds and the API binds.

Relevant code is [startup migration](../../../apps/server/src/lib.rs#L136),
[health listener and readiness](../../../apps/server/src/lib.rs#L212), and
[the SQLite migration transaction](../../../packages/storage/src/sqlite.rs#L28).
