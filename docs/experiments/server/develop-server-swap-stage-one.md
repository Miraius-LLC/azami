+++
[[trials]]

date = "2026-12-15"
topic = "server"
trial_kind = "latency"
title = "Screen client recovery during a development Server handoff"
status = "In progress"
reason = "Check the first client-only change against the previous 66-operation replacement screen."

[[trials]]
date = "2026-12-15"
topic = "server"
trial_kind = "latency"
title = "Qualify command recovery with 67-operation Server swaps"
status = "Stopped"
reason = "Three local samples passed. The isolated TLS runner stopped before its workload because PostgreSQL Server executables were absent."
revisit_when = "Provide PostgreSQL 19 in disposable storage and run the registered 67-operation HTTPS sample with zero failed operations, duplicate or missing effects, and manual recovery."
anchor = "67-operation-qualification"

[[trials]]
date = "2026-12-15"
topic = "server"
trial_kind = "latency"
title = "Run the isolated TLS Server replacement sample"
status = "Stopped"
reason = "The isolated HTTPS workload stopped after one sample with three Member credential refusals during replacement."
revisit_when = "Instrument the preparation and dispatch boundaries to identify the refusals, then rerun the same 67-operation HTTPS workload with zero failed operations, duplicate or missing effects, and manual recovery."
anchor = "isolated-tls-resume"

[[trials]]
date = "2026-12-15"
topic = "server"
trial_kind = "latency"
title = "Verify seat discovery recovery in repeated TLS swaps"
status = "Stopped"
reason = "The first updated TLS sample still had four failed commands during the old Server drain."
revisit_when = "Attribute the failure by RPC on the HTTP drain fixture, then rerun the registered HTTPS repeat series once the drain failure is fixed."
anchor = "tls-seat-discovery-repeat"

[[trials]]
date = "2026-12-15"
topic = "server"
trial_kind = "latency"
title = "Qualify Server replacement after ordering command drain"
status = "Adopted"
reason = "All four same-revision replacements completed 67 operations with zero failures, duplicate or missing effects, or manual recovery."
anchor = "ordered-drain-qualification"

[[trials]]
date = "2026-12-15"
topic = "server"
trial_kind = "latency"
title = "Check reconnect and readiness gates in a TLS Server swap"
status = "Adopted"
reason = "Both drain regressions passed and the isolated TLS replacement completed all 67 operations without failure, duplication, missing effects, or manual recovery."
anchor = "drain-gaps-tls"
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

## Verified local screening repeat

The repeat used PostgreSQL 19.0 with TCP SCRAM, the original fixture,
and a Worker built from `bb5141b3` in all three samples. Both changed
clients were built from verified archives in separate empty Cargo
target and intermediate directories. Both build logs included the
`azami-client` build from the matching archive. No attempt was manually
resent. No product trust settings or regular deployment were used.

| Sample | CLI revision | Server swap | Failed operations | Duplicate effects | Missing acknowledged effects | Manual recovery | Largest CLI response gap |
| --- | --- | --- | ---: | ---: | ---: | ---: | ---: |
| [Control](develop-server-swap-stage-one-verified-control.jsonl) | `c9784805` | `549c63a0` → `c9784805` | 3 / 66 | 0 | 0 | 0 | 585.5 ms |
| [Client-only](develop-server-swap-stage-one-verified-client-only.jsonl) | `499b1ca3` | `549c63a0` → `c9784805` | 3 / 66 | 0 | 0 | 0 | 533.1 ms |
| [Reviewed](develop-server-swap-stage-one-verified-reviewed.jsonl) | `bb5141b3` | `549c63a0` → `bb5141b3` | 0 / 67 | 0 | 0 | 0 | 477.7 ms |

The three samples each completed 52 CLI probe attempts. The reviewed
sample recorded one additional Hook because the create during
replacement succeeded. The control and client-only samples each failed
create, read and wait with `client_unavailable` (exit 8). Their failed
create attempts each had no matching Ledger record. The reviewed
sample returned success for all 52 CLI probes and all 15 Hooks.

The control ran first. A fixture output directory collided with the
client-only binary path before that sample started. The runner was
corrected to keep binaries and sample directories separate, and the
two remaining samples ran under a new admission against fresh
disposable PostgreSQL databases. Keep all three traces. A single local
sample per condition screens command recovery and does not attribute
latency changes or qualify the repeated HTTP and TLS cohorts.

| Phase on the fixture's monotonic clock | Control | Client-only | Reviewed |
| --- | ---: | ---: | ---: |
| SIGTERM to new readiness | 133.6 ms | 73.5 ms | 71.3 ms |
| SIGTERM to Worker loss detection | 10.0 ms | 2.5 ms | 3.5 ms |
| SIGTERM to new subscription | 193.5 ms | 149.1 ms | 149.9 ms |
| SIGTERM to first accepted new-generation snapshot | 195.3 ms | 150.7 ms | 151.2 ms |
| SIGTERM to first durable Receipt acknowledgement | 254.6 ms | 165.4 ms | 162.4 ms |
| Held hook invocation to successful exit | 21.2 ms | 17.4 ms | 17.0 ms |

The held Hook produced one matching Ledger Receipt in every sample.
This fixture used the original probe workload and did not isolate
seat re-verification. The Worker reconnect policy remained the same.
The namespace TLS preflight checked the disposable route and its test
certificate with OpenSSL. It did not exercise the Azami TLS workload
or the deployed route under the default product trust.

<a id="67-operation-qualification"></a>

## 67-operation qualification

Preregister three sequential local HTTP replacements and, if all three
pass, one HTTPS replacement between isolated Linux network and mount
namespaces. Each run starts a fresh PostgreSQL 19 ledger with SCRAM,
starts Server `549c63a0`, and replaces it with `bb5141b3` after a clean
drain. Keep the `bb5141b3` CLI and Worker running. The local executable
SHA-256 values are
`d0e78366634e214ab9d1842f861bbe93d66f0b509a9dfbf4a34aa2af8fe43649`
and `b141bc8af70f1195002f1f750d20585bbdcbd7b090b8681d0c0f976b73876acf`
respectively. These are development builds. Record the Linux executable
digests when built. Only the Linux disposable client build adds the
fixture CA to the bundled roots. Certificate and IP name verification
remain enabled. This qualification uses a test trust root. The default
trust path and the deployed network route remain separate checks.

Apply the [repeat fixture patch](develop-server-swap-repeat-fixture.patch)
to [the original fixture](develop-server-swap-fixture.rs). The resulting
SHA-256 is `54f7a6b262cb20de2a55728784564e8711b7984921793e5bed463b5844089c2a`.
Use the same `worker_receipts` test target and synthetic provider, and run
`develop_server_swap::measure_develop_server_swap` exactly once per
sample. Fix each of the four CLI probe families at 13 attempts, matching
the successful screening sample. Keep the 250 ms cadence, one-second
pre-swap trigger, three-second wait budget and 45-second fixture cap.
Expect 15 Hooks when all creates succeed. Treat an unexpected Hook
diagnostic as a failure even if its process exits zero. On the third
local sample, also try opening the post-swap ledger with the original
Server after the candidate has exited. Rollback refusal is a distinct
compatibility outcome.

Require 67 completed operations, zero failed exits or Hook diagnostics,
one durable effect per accepted create, write and Hook, and zero manual
recovery. Preserve a failed or incomplete trace and stop the series at
the first failed sample. Record response gaps and Worker recovery in
milliseconds on the fixture's monotonic clock. Use the local Apple
Silicon host (18 logical CPUs) and the disposable Linux test host one at
a time under their shared heavy-check queues, with no additional warm-up.
This is an acceptance repeat against the fixed A/B pair, with the
earlier A/A and screening traces retained as context. Four samples can
demonstrate the checked boundaries for this pair and workload.

### Superseded candidate repeat

The first repeat against `bb5141b3` completed all 67 operations with
zero failures, duplicate effects or missing effects. The largest
successful CLI response gap was 527.6 ms and the Worker subscribed
189.6 ms after SIGTERM. The runtime tool shim stopped the runner during
post-sample validation. The first sample's
[raw trace](develop-server-swap-retired-repeat.jsonl) has SHA-256
`7a5a5b6b13dd053003a9e3996b0b0f7eea1ef1e91a4117489228c0192c12e98a`.
The run shut down its disposable database. Two further local samples,
TLS and rollback were unmeasured on this candidate.

### Revised candidate preregistration

The review changed wait preparation deadlines, reader-gate diagnostics
and the interactive waiting notice. Start the full qualification again
with `8470aff5`. Keep the workload, PostgreSQL, baseline, fail-fast
criterion and transport plan above. Build from the pinned archive with
separate, empty Cargo target and intermediate directories, and use the
selected Cargo, Nextest, Bun and jq binaries directly. Capture new binary
digests before sampling. The superseded result is retained as evidence
of that run only.

### Revised candidate results

The local `8470aff5` development binary has SHA-256
`672616bf07b0182b053aea3cf457c15bd9797a9e9b880f9ae61ace9afad41200`.
The baseline binary digest is unchanged. Each macOS sample ran
sequentially under one shared heavy-check admission on Apple Silicon
with 18 logical CPUs and 64 GiB RAM. PostgreSQL reported 19.0 and
each sample had its own SCRAM-authenticated database. Timings include
the probe cadence and depend on scheduling, workload and host.

| Sample | Operations | Failed | Duplicate effects | Missing effects | Manual recovery | Largest CLI response gap | SIGTERM to Worker subscription |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| [Local HTTP 1](develop-server-swap-qualification-http-1.jsonl) | 67 | 0 | 0 | 0 | 0 | 419.0 ms | 129.6 ms |
| [Local HTTP 2](develop-server-swap-qualification-http-2.jsonl) | 67 | 0 | 0 | 0 | 0 | 479.9 ms | 187.6 ms |
| [Local HTTP 3](develop-server-swap-qualification-http-3.jsonl) | 67 | 0 | 0 | 0 | 0 | 449.2 ms | 158.1 ms |
| Isolated TLS | 0 attempted | Unmeasured | Unmeasured | Unmeasured | Unmeasured | Unmeasured | Unmeasured |

Each local trace contains a matched start and finish for 13 operations
of each CLI family and 15 Hooks. Each sample recorded 13 Task creates,
13 Report writes and 15 Receipts, all with distinct expected IDs.
The database was stopped and its temporary files were retained as
evidence. Raw trace SHA-256, in sample order:

- `6e98efd8d9805258eb6b2a4f2883b40af434e6cea910ac63de1456b2396ec102`
- `f1f80ec7fd5a9910d98147a3b95ff3adf691a8163edb2767796c4cc6a18cf79d`
- `bb121869fdfdabee4232f3a11817bb9c3c54ad9b38c73a9960fc9eaa856b444d`

### Rollback of this development pair

After local sample 3 wrote to the Ledger, the candidate drained and
exited. Starting `549c63a0` on that Ledger failed before readiness
during reader registration. The
[filtered diagnostic](develop-server-swap-qualification-rollback.jsonl)
has SHA-256
`41cb1956eb2555552777185b26f934ff34ff9c097d73ddcbee95a0eb5e50c843`.
It reports `server_failed` and asks for a Server that can read the
activated Ledger Events. The earlier trial's Event registry inspection
is documented in [the original swap record](develop-server-swap.md#results).

1. Keep Workers connected and preserve the current Ledger when selecting a fallback.
2. Drain the candidate and confirm its exit before starting the fallback.
3. Use a fallback already verified on a disposable copy of the post-swap Ledger.
4. For this pair, use a compatible roll-forward build because `549c63a0` fails reader registration.
5. Check readiness, authenticated reads and Worker recovery. Treat restoring a pre-swap backup as separate data recovery.

### Isolated TLS attempt

The Linux x86-64 host (32 logical CPUs) built both pinned revisions in
separate work directories. The baseline binary SHA-256 was
`b8e7c0bd6704aa0017c8ee5eefde6b11423d9793501200cdf080c6dc71e2734c`
and the candidate with the fixture CA was
`45684ae323c83faf0a33e08e9d12280cbc859bd0ee78144591150a106d943a12`.
The preflight verified distinct Server and client mount and network
namespaces, successful SIGTERM delivery to a disposable process, and
the certificate for the correct IP with rejection of the wrong IP.
A preflight wrapper initially invoked itself. Its test processes were
stopped before the corrected namespace check and queued attempt.

The queued attempt exited 1 during disposable PostgreSQL setup.
Homebrew's `libpq` supplied `initdb` but the corresponding `postgres`
executable was absent. No database cluster or Server process started.
The [sanitized setup diagnostic](develop-server-swap-qualification-tls-setup.jsonl)
records the stop. The 67-operation workload never started and TLS results
are unmeasured. The regular deployment was untouched.

Resume the registered HTTPS trial once a disposable PostgreSQL 19
server distribution is available. The intended route uses only an
isolated build with the fixture CA. Verification with the default
client roots on the actual deployment remains separate.

The sanitized setup diagnostic has SHA-256 `89b0d178447a43c37c99d8288494739b763598259411407aa3e0c63c2602e3e8`.

<a id="isolated-tls-resume"></a>

### Isolated TLS resumption

Use the pinned Linux `549c63a0` baseline, `8470aff5` candidate and
fixture binary from the stopped attempt. Use the same private veth
route between Linux client and Server namespaces, TLS certificate and
disposable client trust root. PostgreSQL 19.0 runs on the Apple Silicon
host from the verified Homebrew Server tools, with SCRAM and a private
Unix socket forwarded over SSH into the fixture's shared directory.
PostgreSQL has no TCP listener. Verify `SELECT 1` through that socket
before queueing the workload and again at admission. This placement
adds a network leg to Ledger access and affects measured latency.

Run one sample with the same 67 operations and 45-second sample cap.
There is no control or rollback rerun. Keep the original stop record.
Stop at an unsuccessful sample and retain its observed counts. Stop
if preparation cannot reach the test within 30 minutes.

#### TLS resumption results

`SELECT 1` returned `1` through the forwarded socket before admission.
The Server reported PostgreSQL 19.0. The Azami route used HTTPS between
separate Linux namespaces and the disposable client trusted the test CA
with normal certificate and IP name verification enabled. The actual
deployment route under the default roots remains unmeasured.

| Sample | Planned | Executed | Failed | Duplicate effects | Missing acknowledged effects | Manual recovery | Largest CLI response gap |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| [Isolated TLS 1](develop-server-swap-qualification-tls-1.jsonl) | 67 | 66 | 3 | 0 | 0 | 0 | 1,126.0 ms |

All 52 CLI probes ran. Three commands failed with
`client_member_credential_rejected` (exit 15). The failed create had
no Ledger record and generated no Hook, so 14 of the planned 15 Hooks
ran. All 14 were acknowledged and recorded. The Ledger contains 12
probe creates, 13 writes and 14 Receipts, each once.

| Boundary | Time from SIGTERM |
| --- | ---: |
| Old Server exit | 26.8 ms |
| Replacement ready | 189.5 ms |
| Failed read | 246.5 ms |
| Failed wait | 257.1 ms |
| Failed create | 297.3 ms |
| Worker subscribed | 330.4 ms |
| New-generation snapshot accepted | 375.2 ms |

All three failed commands were in flight before SIGTERM and returned
after replacement readiness, before the Worker resubscribed. The trace
does not identify which RPC refused the credential or establish that
missing observation was its only cause. The longest response gap was
in the write probe stream. The result is specific to this isolated path,
where SQL also crossed the private SSH forward. No comparison run or
second HTTPS sample was started. The runner exited 1, closed the
forward and stopped the disposable database.

The raw trace SHA-256 is
`2d8cbad388a048218b52411463738ff870eb63ad453fef8e77f33678cb183239`.

<a id="tls-seat-discovery-repeat"></a>

### Seat discovery recovery in repeated TLS swaps

The trace does not identify the original three RPCs or the process that
generated the errors. The API path is direct HTTPS between the two
fixture namespaces. The SSH forward carries PostgreSQL only. The refusals
returned after the old process exited and the new listener was ready,
but a refusal already buffered by the old process cannot be excluded.

One path fits the evidence. Server `549c63a0` does not implement
Formation Entry, so work that negotiated with it can fall back to
`DiscoverMemberSeats` during the switch. Before Worker reconnection or
a fresh snapshot, discovery returned a generic 403 for missing
observation. The legacy client mapped that refusal to
`client_member_credential_rejected`. A deterministic HTTP test
reproduced that 403 against a valid stored seat without a snapshot;
the test shows that this failure path does not require TLS. In this TLS
sample the Worker snapshot arrived after 375.2 ms, compared with
140.9–188.6 ms in the three local HTTP samples. The trace supports a
larger window in this setup and leaves the precise source of the three
refusals unverified.

Candidate `9c61f0e6` returns the existing typed temporary observation
failure from seat discovery after checking the enrolled Worker and
matching active seat. Known session mismatches and invalid credentials
still fail immediately. The client retries only the typed failure
within the original deadline. The HTTP regression checks the gap both
before Worker reconnect and before the first snapshot, then confirms
rejection of a conflicting session and successful discovery from a
matching snapshot.

Repeat the resumed HTTPS trial in the same Linux namespaces with the
same pinned baseline, fixture CA, test fixture and SSH-forwarded
disposable PostgreSQL 19.0. Rebuild only the candidate in the existing
isolated source and target directories and record its SHA-256. Verify
`SELECT 1` across the socket before admission. Run three fresh
databases in order under one queue admission, with no added warm-up or
control. Each sample has the same 67-operation target and 45-second
cap. Stop the series at the first unsuccessful sample and preserve
all observed counts.

#### Repeat series stopped after sample 1

The candidate binary SHA-256 was
`f41f87c4466dc5114d54e04be0150609673a1fe90dbc9b7671a9c2b2f915659e`.
PostgreSQL 19.0 answered `SELECT 1` over the private socket. The
qualification stopped after the first TLS sample. The two remaining
samples were not started.

| Sample | Planned | Executed | Failed | Duplicate effects | Missing acknowledged effects | Manual recovery | Largest CLI response gap |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| [Discovery fix TLS 1](develop-server-swap-seat-discovery-tls-1.jsonl) | 67 | 66 | 4 | 0 | 0 | 0 | 868.4 ms |

Write, wait, and read returned `client_member_credential_rejected`
(exit 15) at 7.2, 7.6, and 7.9 ms after SIGTERM. Create returned
`client_unavailable` (exit 8) at 13.5 ms. The unsuccessful create and
write had no Ledger records. The corresponding create produced no
Hook. All 52 CLI probes and 14 Hooks completed. The Ledger contains
12 probe creates, 12 writes and 14 Receipts. The private forward closed
and the disposable database stopped.

The Worker reported interruption after 3.4 ms. All four failures
finished before the old Server exited at 24.0 ms. The replacement was
ready at 141.0 ms. The Worker subscribed at 337.3 ms and the
new-generation snapshot became current at 382.2 ms. The replacement
could not have returned these four failures. There was no TLS
intermediary. The failing legacy RPC and remote versus local origin of
the create transport error are unverified.

On the old revision, drain ends the Worker delivery stream
(`549c63a0:apps/server/src/workers.rs:184`). Dropping its subscription
clears the connection and expires its projection
(`549c63a0:apps/server/src/workers/registry.rs:789`, `:1102`).
An already admitted request can then fall through the generic refusal
in legacy Member authentication or seat discovery
(`549c63a0:apps/server/src/workers.rs:398`, `:684`).
These paths are consistent with the timestamps, but the trace lacks
the RPC discriminant. Extending the new Server's wait for a verified
seat cannot change a refusal from the old Server during its drain.

Raw trace SHA-256
`7c68591a3e58844968bfef9fb9f1d3776b9241c551e4cfecf9fe00c9f42efdbd`.

<a id="ordered-drain-qualification"></a>

### Ordered drain qualification

Use candidate `8bef9923` for the outgoing and incoming processes.
The same-revision replacement exercises the new gate on the outgoing
Server. The production `549c63a0` process lacks that gate, so the first
rollout is a separate compatibility boundary. Keep the fixed 67
operation schedule, 45-second cap and PostgreSQL 19.0 SCRAM. At setup,
supply the now-required synthetic Team name using the
[fixture patch](develop-server-swap-named-fixture.patch) on top of the
registered qualification fixture. Keep the same Task and Hook inputs.

Run one loopback HTTP sample on the Apple Silicon host and, if it
passes, three Linux TLS samples in the existing topology with a fresh
forwarded database per sample. Use one work item in the shared queue at
a time, no delay injection, and no developer or production credentials.
Check `SELECT 1` before sending operations. Halt at the first failed
sample. Require zero failures, duplicate effects, missing acknowledged
effects and manual recovery. Record CLI response gaps and SIGTERM to
old Server exit and new Worker snapshot separately. The deterministic
HTTP regression covers requests arriving during the gate transition,
independent of when a timed probe lands.

Updated fixture SHA-256 is `9d18b8f081d6cafebd2bcaeb93d83194f396db4b6e68069060c24b87e038e2fa`.

#### Ordered drain results

All four runs confirmed PostgreSQL 19.0 before sampling. Each completed
52 CLI probes and 15 Hooks, and recorded 13 creates, 13 writes, and 15
Receipts with distinct expected IDs. There were no failed commands,
duplicate effects, missing acknowledged effects, or manual recovery.
TLS was direct HTTPS between the isolated Linux namespaces. The client
used the fixture CA and retained the normal certificate and IP name
checks. The SSH forward was for the PostgreSQL socket only. The default
trust path on the deployment remains unmeasured.

| Sample | Operations | Failed / duplicate / missing | Largest CLI response gap | SIGTERM to old exit | SIGTERM to new readiness | SIGTERM to fresh snapshot |
| --- | ---: | --- | ---: | ---: | ---: | ---: |
| [HTTP](develop-server-swap-ordered-drain-http.jsonl) | 67 | 0 / 0 / 0 | 496.2 ms | 28.5 ms | 89.2 ms | 226.3 ms |
| [TLS 1](develop-server-swap-ordered-drain-tls-1.jsonl) | 67 | 0 / 0 / 0 | 761.1 ms | 19.9 ms | 181.5 ms | 339.8 ms |
| [TLS 2](develop-server-swap-ordered-drain-tls-2.jsonl) | 67 | 0 / 0 / 0 | 1,206.8 ms | 76.9 ms | 209.3 ms | 594.5 ms |
| [TLS 3](develop-server-swap-ordered-drain-tls-3.jsonl) | 67 | 0 / 0 / 0 | 706.8 ms | 14.0 ms | 161.5 ms | 340.6 ms |

The existing two-second grace still covers both admission drain and
listener shutdown. No sample used the full grace. Different builds,
routes and scheduling prevent attributing differences in duration to
the change. The earlier `client_unavailable` in the unfixed outgoing
Server's drain returned about 226 ms after invocation, far inside the
configured unary deadline. The available trace does not identify
whether an RPC was refused before dispatch or a socket was interrupted
during its response.

The macOS candidate SHA-256 was
`26c4ebc737819afc2d7b5350e60c3b6e08889796897217df370ffbe08fcf9391`.
The Linux candidate with the temporary CA was
`841a507e34f2d43dce64be64c9daff3445362322942339616adcc2aaf80f225b`.
Raw trace SHA-256 values in table order:

- `4d10c4d3f6a5cc834cf605ec2b4228e3e7579a8aa3f352e0a6db1add36600eb8`
- `aebbbdcc036635d1a5f1b06258dcd5235c3a3c9496e623984412a4992f5e6d81`
- `7da45259b08b380e8b40a4aa5d42fe930642324d797c89fcbce84bfc2554c0f7`
- `9a9d23ce24f643bed1b7ed79d7dcb01d5a4ace38c9f5746bd3c85f9df7089001`

The fixture processes and PostgreSQL clusters exited and the SSH
socket forward was closed. Focused Server and client tests passed (8)
as did the localized CLI guidance test and strict validation of this
OpenSpec change. The full workspace check was not run.

#### First rollout from the unpatched Server

1. PostgreSQL rolls back uncommitted transactions when the Server disconnects and retains committed Events.
2. A lost reply can hide a committed write. Reconcile the original Command ID and intent before repeating it.
3. A forced exit can leave reader registration and ambiguous replies behind. Use a short quiet window and a normal drain for the first rollout.

<a id="drain-gaps-tls"></a>

### Late reconnect and readiness gates

Candidate `86a01ede` descends from batch 17 merge `f327e558`.
A Worker generation publication or subscription installation holds the
existing Server phase read guard across the ready check and mutation.
Quiescing keeps both listeners moving while admitted unary handlers
finish. The change adds no phase, admission counter or timing setting.

The deterministic tests hold an admitted read while delaying reconnect
behind the existing observation lock and check a new readiness connection
under the same drain boundary. With the guard and probe polling disabled,
the reconnect returned 200 instead of 503 and the fresh readiness request
timed out with the listener held open and unpolled. The measured one-minute
host load was 15.6–15.7 on 18 logical CPUs. With both fixes, the same tests
passed at the same deadlines.

Use `86a01ede` in both Server processes. Build in the same isolated
Linux workspace with the fixture CA and ordinary certificate and name
verification. Reuse the named fixture and the private veth route. Run
one 67-operation sample with the same 45-second cap, PostgreSQL 19.0,
SCRAM, and a fresh database over the private Unix socket forward.
Check `SELECT 1` first. Keep one heavy queue admission and no additional
control run. Require zero failed operations, duplicate effects, missing
acknowledged effects and manual recovery. Preserve a partial trace and
record host load if the run times out.

Both pinned Server processes and the CLI used the patched Linux binary
with SHA-256 `473c1c0da5d4329b0087926e7ac89ae4d16abd775d932ef94aa81863e7bc3515`.
`SELECT 1` succeeded over the private PostgreSQL 19.0 socket. The HTTPS
preflight accepted the matching IP and rejected the wrong IP. The
deployment route with default trust was outside this sample.

| Sample | Operations | Failed | Duplicate effects | Missing acknowledged effects | Manual recovery | Largest CLI response gap |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| [Final drain gates TLS](develop-server-swap-drain-gaps-tls.jsonl) | 67 | 0 | 0 | 0 | 0 | 747.5 ms |

From SIGTERM, the outgoing process exited after 17.3 ms, the replacement
was ready after 156.6 ms, and the new-generation snapshot was accepted
after 328.0 ms. The Linux one-minute load went from 27.68 to 22.52 on 32
logical CPUs. There were no workload timeouts. The queue, fixture,
private forward and disposable database shut down successfully. This is
one acceptance sample, with no latency comparison.

Raw trace SHA-256
`cb552ef4ed4221a9eeb0b6f157eb6f4a3938b8b8258e162090f8a3d22b2fcc59`.
