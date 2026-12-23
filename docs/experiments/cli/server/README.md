# Server CLI experiments

[CLI experiments](../README.md)

| Operation | p50 / p95 (ms) | RPCs | Evidence |
| --- | ---: | ---: | --- |
| Server check-ready | 10.0 / Not measured | 1 | [Command census baseline](../startup/all-commands-census.md#results). Its tail column is the observed maximum. |
| Server start, time to ready | Not measured in the checked-in CLI records | Not measured | The census uses an already-running Server. |

No CLI readiness before/after comparison is available in this area. See the
[Server experiments](../../server/README.md) for service-side trials.
