# Node CLI experiments

[CLI experiments](../README.md) · [Merged release command timings](../startup/cli-cutover-coverage.md#merged-release-baseline)

The [installed CLI baseline](../startup/command-latency-baseline.md#results)
does not include a standalone Node lookup. Warm p50, p95, connection
count, and RPC count are unmeasured. The
[Worker start row](../worker/README.md#installed-cli-baseline) times a
separate operation through its authenticated Node marker.

## PostgreSQL exchanges

[PostgreSQL 19 command census](../postgres-command-round-trips.md#results) covers these forms.

| Command | PostgreSQL exchanges per invocation |
| --- | ---: |
| `server node list` | 0; rejected by the CLI (exit 2) |
