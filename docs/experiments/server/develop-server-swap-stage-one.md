+++
date = "2026-12-15"
topic = "server"
trial_kind = "latency"
title = "Screen client recovery during a development Server handoff"
status = "In progress"
reason = "Check the first client-only change against the previous 66-operation replacement screen."
+++

# Stage 1 Server replacement recovery

## Preregistration

Follow the [initial swap fixture](develop-server-swap.md#preregistration),
using fresh disposable PostgreSQL 19/SCRAM databases and the same
synthetic Worker and hook workload. First isolate the client-only change
with a baseline using the merged development binary and a candidate CLI
built from the first implementation commit. Keep both Server binaries
and the Worker code fixed across clients. Replace `549c63a0` with the
merged development Server at one loopback origin, run one baseline and
one candidate in that order, and compare the prior 66-operation screen
with the actual probe counts if reconnect timing changes the count. No
warm-up replacement. Record accepted outcomes, duplicates, failed
writes without a record, monotonic interruption and recovery timing.
Retain preflight and partial attempts. This checkpoint does not qualify
remote TLS, full Stage 1 acceptance, or Event activation rollback.

Bound each command by the fixture's original eight-second cap and each
run by 45 seconds. Use the existing 250 ms workload cadence, one second
of probes before SIGTERM and two seconds after Worker replacement
recovery. No manual replay of failed writes. Check build identities,
fixture/checksum, toolchain, machine load, and endpoint isolation before
starting. Count the held hook's local acceptance independently of
Ledger reconciliation.
