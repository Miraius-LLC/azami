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

## Stage 1 qualification plan

Run the same-build and old-to-new cohorts five times each on local HTTP
and on remote HTTPS with certificate verification enabled. Use
PostgreSQL 19 with SCRAM and a fresh Ledger in every trial. Preserve
the Worker and the Team on the same origin across each swap.

In addition to the checkpoint workload, run Member list and show from a
pane with seats in two Teams and Operator Team show with its original
selector. Keep a Result pending through a replacement, then confirm it
from the first unconsumed wait cursor. Exercise lost read and write
responses and a swap between preparation and execution in separate
fault trials. Record the existing deadline, final diagnostic, and
any operator action taken. Record TLS authority or validation failures
separately from connection failures.

On the fixture's monotonic clock record the stop signal, Worker loss,
replacement readiness, the Worker subscription, the first accepted
new-generation snapshot, the first successful verification of the
original seat, and the durable Receipt acknowledgement. Report the
local hook request-to-acknowledgement interval separately and verify the
original Receipt in the Ledger. Report the largest gap between successful
client responses and the number of failures, duplicate effects, missing
effects and manual recovery actions in each run.

Compare an early first reconnect and parallel provider snapshot
acquisition only after the baseline phase timings are recorded. Reuse
the same fixture, workload and deadline under each condition. Retain
long-outage backoff and verify that input waits for a current snapshot
from the newly issued generation. A routine cohort qualifies only with
zero failures, duplicates, missing effects and manual recovery.

Apply [the qualification fixture patch](develop-server-swap-stage-one-fixture.patch)
to a disposable copy of the original experiment fixture before adding it
to the receipt test target. Keep the checkpoint fixture unchanged.
The patch uses Worker lifecycle observations for subscription, snapshot
acceptance and receipt acknowledgement and adds separate seat and
scope probes. Attribute the held hook's interval by matching its
Delivery ID with the local intake and the final Ledger record.

For verified HTTPS, use two disposable network namespaces connected by
a private veth pair. Set `AZAMI_SWAP_API_BIND` to the Server-side address
and `AZAMI_SWAP_TLS_ORIGIN` to the HTTPS origin with `{port}` for the
fixture's selected port. Keep `api.pem` and `api-key.pem` in the fixture's
private directory. Add the temporary CA to the bundled WebPKI roots
only in the disposable build, leaving certificate and name verification
enabled. Report this as isolated TLS recovery with a test trust root.
The deployed route using the default client roots is a separate check.
Keep the readiness listener local and verify the fixtures cannot reach
a regular deployment.
