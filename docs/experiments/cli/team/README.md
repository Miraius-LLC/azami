# Team CLI experiments

[CLI experiments](../README.md)

| Operation | p50 / p95 (ms) | RPCs | Adopted change |
| --- | ---: | ---: | --- |
| Team list, routine HTTPS fixture | 10.76 / 12.97 | 2 for seated list | TCP_NODELAY: 51.59 / 54.98 → 10.76 / 12.97 ms. [HTTPS reads](../startup/tcp-nodelay-routine-reads.md#results) |
| Team list, seated loopback | 10.670 / Not measured | 7 → 2 | Shared Formation entry: 3 → 1 connections and 15.310 → 10.670 ms median. [Seated lists](seated-list-entry.md#results) |
| Team rename and close, seated | Not measured | 7 → 2 | Shared Formation entry: 3 → 1 connections for each command on both backends. [Team mutations](seated-team-mutation-entry.md#results) |

The [command census](../startup/all-commands-census.md#results) includes
Team create, show, rename, and close. Its tail column is the observed maximum.
