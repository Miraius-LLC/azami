# PostgreSQL CLI smoke timeout during input abandonment

## Conditions

The December 12, 2026 audit at commit `5b1e5050` used
`cargo xtask check --postgres` with a disposable PostgreSQL 19.0
database. The retained result does not specify the OS or concurrent
load for this attempt. The [CLI smoke fixture](../../../apps/azami/tests/cli_smoke.rs)
exercises removal of unresolved Delivery input with
`azami run abandon-input` under a 1,200 ms client unary deadline.

## Observations

The first run passed 20 of the 22 PostgreSQL-specific tests selected
across the workspace by `cargo xtask check --postgres`. The database
used trust authentication, which did not exercise the expected password
rejection.
Separately, the input abandonment case reached the client deadline and
returned `client_outcome_unknown`. A database log recorded a writer
lock wait of about 2.06 seconds around the failure. The observation did
not identify that wait as the operation that timed out or establish
whether the command committed.

On a fresh disposable PostgreSQL database using SCRAM, the same
workspace selection passed all 22 tests once, including input
abandonment. The timeout did not recur in that
run. These runs do not establish the cause of the timeout or the effect
of changing authentication on it. No retry policy or timeout change
was selected.

## Follow-up conditions

Use the [disposable PostgreSQL procedure](../../development.md#continuous-integration)
with SCRAM and the same CLI deadline. If the timeout recurs, retain
timestamps for the client deadline and writer lock along with the
command ID and query that ID in the Ledger before attributing the delay
or judging whether a write was lost.
