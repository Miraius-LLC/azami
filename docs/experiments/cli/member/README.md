# Member CLI experiments

[CLI experiments](../README.md)

| Operation | p50 / p95 (ms) | RPCs | Adopted change |
| --- | ---: | ---: | --- |
| Member list, routine HTTPS fixture | 10.42 / 11.64 | 2 for seated list | TCP_NODELAY: 51.21 / 52.66 → 10.42 / 11.64 ms. [HTTPS reads](../startup/tcp-nodelay-routine-reads.md#results) |
| Member show, routine HTTPS fixture | 11.09 / 13.49 | 2 in the census | TCP_NODELAY: 92.66 / 94.71 → 11.09 / 13.49 ms. [HTTPS reads](../startup/tcp-nodelay-routine-reads.md#results) |
| Member list with an explicit Team, seated loopback | 10.110 / Not measured | 7 → 2 | Shared Formation entry: 3 → 1 connections and 15.548 → 10.110 ms median. [Seated lists](../team/seated-list-entry.md#results) |

The [command census](../startup/all-commands-census.md#results) also records
Member add, move, and delete. It reports medians and observed maxima.
