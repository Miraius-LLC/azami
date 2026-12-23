# Worker CLI experiments

[CLI experiments](../README.md)

| Operation | p50 / p95 (ms) | RPCs | Evidence |
| --- | ---: | ---: | --- |
| Worker pairing | 45.0 / Not measured | 1 | Command census baseline. |
| Worker join | 21.7 / Not measured | 2 | Command census baseline. |
| Worker recover | 16.6 / Not measured | 1 | Command census baseline. |
| Worker revoke | 11.2 / Not measured | 1 | Command census baseline. |
| Worker status | Not measured in the checked-in CLI records | Not measured | The pending status trial will live at worker-status-latency.md in this directory. |

The [command census](../startup/all-commands-census.md#results) reports
observed maxima. For an adopted startup change and its before/after
results, the single-sample portable SHA-256 fixture went from 10.97 to 1.87 s
for copying and hashing, and from a 15 s timeout to 2.18 s for initial
admission. See [Managed Worker startup with software SHA-256](../../worker/managed-startup-sha256.md#results).
