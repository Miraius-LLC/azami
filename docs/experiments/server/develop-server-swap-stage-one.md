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

## Checkpoint attempt with reused build artifacts

Both local HTTP samples ran on macOS with disposable PostgreSQL 19.0
and TCP SCRAM. Both replaced Server `549c63a0` with `c9784805` and kept
the same Worker fixture. The control CLI was `c9784805` and the
client-only candidate was labeled `499b1ca3`. The fixture had SHA-256
`9179520fe1b4dbeb8d375bfa1bee9f24fb7fddcb56c0968c9e9178855bb79b3f`.
The targeted client test and both fixture invocations exited 0.
The fixtures record failed user operations rather than treating them as
test-process failures.

The two archived source trees incorrectly shared a Cargo build directory.
The candidate's CLI binary build log did not rebuild `azami-client`,
the crate containing the change. The targeted test used a test artifact
and does not establish the contents of that CLI binary. Retain this
attempt and exclude it from candidate comparisons and release decisions.
For each repeat assign separate, empty Cargo target and intermediate
build directories to the exact archived source.

| CLI | Failed operations | Duplicate effects | Missing acknowledged effects | Largest successful-response gap | Worker interruption to new subscription |
| --- | ---: | ---: | ---: | ---: | ---: |
| [Merged control](develop-server-swap-stage-one-control.jsonl) | 3 / 66 | 0 | 0 | 589.5 ms | 143.1 ms |
| [Client-only label, binary unverified](develop-server-swap-stage-one-client-only.jsonl) | 3 / 66 | 0 | 0 | 491.7 ms | 158.3 ms |

The counts cover the four CLI probe families and 14 hook commands per
sample. For each CLI family the gap brackets the failed exits, or
brackets SIGTERM if that family had no failure. All six failures were
`client_unavailable` (exit 8) from create, read and wait. They completed
after the old process exited and before the replacement reported ready.
Each failed create had no Ledger record. The held hook finished within
40.8 ms in the control and 24.7 ms in the candidate, measured from its
local invocation, and each had one matching Ledger Receipt. Neither
sample used manual command recovery. Both rollback checks retained the
existing Event-activation refusal.

The matched command failures guide reproduction. The unverified binary
prevents attributing the outcomes to the proposed retry.
The response gaps include the probe interval. The checkpoint did not observe snapshot acceptance or
positive seat re-verification separately. The next candidate retries
classified infrastructure unavailability during proof preparation,
which cannot execute the write, and retains the original deadline.

For the isolation repeat, run the original 66-operation workload with
three CLI configurations. Use the same reviewed Worker and the same
fixture in all three. Keep `549c63a0` → `c9784805` for the control and
first client-only change. Use `549c63a0` → the reviewed candidate for the
end-to-end sample. Build each changed CLI in its own empty target and
intermediate build directories, and retain the build logs. A single
sample of each is a screen before the qualification cohorts.

The first isolated-build attempt stopped before compilation when the
toolchain shim rejected the archived checkout's local configuration.
It produced no operational samples. The repeat uses the already
selected Cargo and Nextest executables directly and leaves the
operator's toolchain trust configuration alone.
