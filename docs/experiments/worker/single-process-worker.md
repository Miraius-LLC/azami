+++
date = "2026-12-21"
topic = "worker"
trial_kind = "memory"
title = "Compare managed and single-process Workers"
status = "Declined"
reason = "Single-process PSS fell by 17.02 MiB, but a stopped Worker lost all six Receipts offered during replacement."
revisit_when = "A candidate can accept and durably acknowledge new Receipts inside the existing hook deadline throughout an update, including candidate failure."
+++

# Managed and single-process Workers

## Preregistration

Compare the existing managed launch and standalone launch at
`4ed5798dbcb2b8e759f4bc19ec905204f3b7f3c7`. Use the same binary,
an isolated loopback Server and new SQLite Ledger, fake pane observation,
fresh HOME and runtime, and no real service manager, provider or account.
Repeat managed/standalone/standalone/managed with the same fixture.
Measure the sum of Linux PSS per Worker mode once the same fixture can
observe the pane. On macOS use physical footprint if a paired
service-safe fixture is available. Keep filesystem layout comparable and
report RSS separately. Exclude the Server and provider processes.

Use the shipped hook, listener and spool. Test three distinct intake
points: before replacement, while no single-process Worker is listening,
and after recovery. A gap of 1.5 seconds represents the stated case of
an update taking seconds. Verify actual hook acknowledgment and spool
evidence, and separate already persisted Receipts from brand-new
Receipts. For managed, keep the host alive while it replaces its child
and check the same socket. Exercise the old image recovery after a
candidate startup failure and separately measure Server and pane
observation recovery. Use actual Message, Task and Report delivery if the
fixture can establish the supported native path. Do not substitute an
observation timestamp for delivery latency. Any missing Receipt in an
in-scope gap rules out a standalone stop/start cutover for this contract.

## Conditions

Reproduce the [fixture](../../../xtask/src/experiments/native/worker.rs)
with `cargo xtask experiment single-process-worker BINARY` on Linux.
The recorded run reused a release binary built
at the baseline revision, with embedded revision checked and the same
bytes used in both modes until a replacement image was needed. The
[recorded output](single-process-worker.txt) has SHA-256
`cc09e8494e7ef0c4f233c415dab37742326155742504f174c0852fd3e833ac7f`.
Linux x86-64, local loopback HTTP, one fake provider pane, local shared
memory for SQLite, system defaults for the Worker runtime. A file-only
systemd manifest selected the real managed host path. The fixture never
interacted with the service manager. All test Workers, Servers and the
provider endpoint were disposable. The artifact's installed memory
figures should not be compared directly with the earlier process survey.

The first attempt failed before measuring because the fixture shadowed
the HTTP module. The second attempt reproduced the standalone failure
and provided an exploratory memory check. Candidate timing was
uncontrolled in the managed arm of that attempt. In the recorded
comparison, the fixture first waited for the old child to exit and
blocked the new child's snapshot before sampling. It asserted the child
was still unready and the original listener inode survived. In
standalone, it asserted the socket path was absent after stop. Three new
framed hook invocations ran per gap. The fixture examined durable files
for all three IDs while the managed child was still paused. The gap was
held for 1.5 s in both modes. Hook timings cover process invocation to
exit. These synthetic IDs measure durable local intake. Their final
Ledger settlement and actual Message, Task and Report arrival were not
measured by this fixture.

## Results

| Metric | Managed host and child | Single process |
| --- | ---: | ---: |
| PSS, MiB, two runs | 31.349, 31.353 | 14.340, 14.329 |
| Median PSS, MiB | 31.35 | 14.33 |
| New Receipts durably saved during the gap | 6/6 | 0/6 |
| Hook invocation around steady service, ms | 2.8–4.0 | 3.3–4.5 |
| Hook invocation during replacement, ms | 2.6–3.4 with durable acknowledgment | 1.6–2.4 to a socket-not-found diagnostic |
| Snapshot after provider subscription was cut, ms | 507.1–507.9 | 506.5–507.9 |
| Snapshot following replacement Server becoming ready, ms | 103.5–154.5 | 76.7–127.2 |
| Candidate fails early | Rejected candidate; old child continued and acknowledged a hook in both runs | Exit 42; fixture relaunched old image, next snapshot in ~1,535 ms including forced gap |

The single process saved **17.02 MiB PSS** (54%) under this Linux
fixture. Provider snapshot times measure resubscription to a fake
window. Server-restart times use the next observed snapshot after
readiness as a proxy. With two runs per mode they cannot rank delivery
latency. Linux RSS was not collected in the final comparison. No paired macOS
footprint measurement was taken. The earlier macOS survey measured
8.52 MiB for a managed host and 8.81 MiB for its delivery child. Driving
the genuine macOS managed launch here would require an isolated launchd
job or a harness entry. This comparison already failed the local intake
requirement on Linux.

### Parent responsibilities and where they would go

| Host role | Single-process owner or gap |
| --- | --- |
| Hold the receipt lock and listener; authenticate peer, resolve provider evidence, durably acknowledge intake | Standalone Worker already handles this while running. The hook has no spool-writing path when the listener is absent. |
| Keep and re-open ordinary and late Receipt spool; bound pending items; fence claims, stale replies and child generations; reconcile in-flight sends | Standalone Worker already owns the durable spool and forwards directly over its current connection. Claims, transfer acknowledgments and compatibility negotiation between parent and child can disappear with that boundary. |
| Observe local providers while the child is absent; refresh hook-derived discovery and route continuation evidence to the current child | Standalone Worker owns those paths while running. The observation and listener disappear together during stop/start. |
| Publish installer/control endpoint and status; serialize install, probe/copy immutable candidate, tie admission and readiness to generations; record recoverable handover | The launcher would need to verify the candidate and own activation and failure reporting. The standalone test used an external fixture to restart the prior image. It does not supply automatic operational fallback. |
| Retire old delivery generation, reap its child, supervise shutdown, keep the service main process and identity stable | A one-process service can stop itself cleanly and have a manager track its own PID. The current service update uses a stable host to preserve intake and avoid a failed candidate replacing the running child. |
| Report startup, admission, recovery and intake faults | Existing execution and manager status can describe the single process. Managed status and logging references that still serve other modes must be kept or deliberately migrated. |

Legacy source boundaries in the baseline revision are
`apps/azami/src/managed_worker.rs:1363` (host),
`apps/worker/src/receipt_host.rs:115` (spool and claiming), and
`apps/azami/src/managed_worker.rs:1103` (child retirement and replacement).
See also [service status](../../../apps/azami/src/worker_service.rs#L1115) and
[standalone Worker](../../../apps/azami/src/main.rs#L2939).
The [hook connect path](../../../apps/worker/src/delivery.rs#L7232)
retries an existing socket that refuses a connection, every 25 ms, under
the full 900 ms hook deadline. A missing path returns immediately. The
happy path writes the spool only after validation by the Worker.

## Decision

Declined the existing single-process stop/start replacement. Six of six
new Receipts missed durable intake even though the standalone Worker
was able to observe the pane again. The current retry and spool cannot
cover a gap of seconds. Keeping the listener descriptor open in an
external service manager could cover connection establishment. It would
still need a live receiver to validate, save and acknowledge within the
hook's 900 ms budget. Extending the hook deadline across multi-second
upgrades adds provider latency and still needs an outcome for longer
failures. A hook-side durable queue would have to retain enough context
to apply the existing intake checks later. It would be a new design
with migration, retry and trust questions. None of these alternatives
was implemented in this trial.

This branch removes zero product lines. The managed module has 1,874
lines and the host Receipt module 425 at the baseline. Together these are
a gross count of 2,299 lines to inspect if a compatible replacement is
found. It is not an estimate of net deletion. For example, the managed
Claude relay uses the managed module's socket type, and service status
and safety checks still need an owner. No installed service was
restarted, no production code changed and the trial has no new
dependencies.

## Revisit conditions

Reopen a smaller candidate with an explicit owner for validated,
durable acceptance during replacement and failed replacement. Require
zero missing or duplicate Receipts, automatic Server and window
recovery, a paired macOS footprint measurement, and an end-to-end
Message, Task and Report latency comparison against A/A variation.
