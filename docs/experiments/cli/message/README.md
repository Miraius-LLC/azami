# Message CLI experiments

[CLI experiments](../README.md)

| Operation | p50 / p95 (ms) | RPCs | Adopted change |
| --- | ---: | ---: | --- |
| Message list, deployed client crossover | 29 / Not measured | Not measured | TCP_NODELAY crossover: 122 → 29 ms p50 and 543 → 396 ms p90. [Deployed crossover](../startup/tcp-nodelay-routine-reads.md#deployed-cli-comparison) |
| Coordinator announcement | Not measured | 2 on 1 connection | Shared Formation entry qualified on both backends. [Announcement counts](coordinator-announcement-entry.md#results) |

[Formation hot paths](../task/formation-hot-path-latency.md#one-successful-invocation)
and the [command census](../startup/all-commands-census.md#results) record
earlier Message read and write timings and request counts.
