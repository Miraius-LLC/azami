+++
date = "2026-12-21"
topic = "worker"
trial_kind = "memory"
title = "Measure the managed single-process Worker"
status = "Declined"
reason = "Reverted in 57301d8f to restore the managed parent and delivery child."
revisit_when = "A same-PID replacement preserves validated Receipt intake on success and on candidate failure."
+++

# Single-process Worker under service startup

## Preregistration

Use the same one-pane fixture as the [earlier trial](single-process-worker.md).
On Linux, compare the release executable at
`b500d6c59c86952d467568f8d74aeade8f246cfc` with the stage-one executable
using verified systemd startup files in a temporary HOME, without
registering a real unit. Run old/new/new/old with an isolated loopback
Server and SQLite in shared memory. Measure total Worker PSS after
initial observation. On macOS, use a new launchd label and a separate
temporary HOME to test the new managed startup and measure the Worker's
physical footprint and RSS. A previous-version app compiled to recognize
only the ordinary service label is outside this isolated macOS fixture.

Check the same saved provider endpoint and Node, one process, and a
saved PATH override. Stop the disposable Server while the new Worker
is running, send a real hook, and verify that its spool file is still
present after restarting the Worker. The synthetic hook is not a Ledger
receipt for a live Task. Run the existing application tests for Receipt
replay and one Ledger event per identifier separately from the probe.
No existing service, unit, credential store, user HOME or Ledger may be
used. Stop each fixture and verify its temporary state is gone.

## Conditions

Run `cargo xtask experiment single-worker-stage1 NEW OLD` through the shared
queues on Linux. On macOS, omit `OLD`. The [normalized output](single-worker-stage1.txt) identifies the
artifacts (SHA-256 `24c995431e95a4bbc060c775e9de0b34d02defd75207914ae7ff757240b0001d`). Linux used x86-64 and the same release settings for the old
and new binaries with the fixed one-pane workload. macOS used arm64
and a unique disposable LaunchAgent. Both used a synthetic, local
enrollment and isolated runtime, spool and Server. The old macOS
production image requires the ordinary service label for its managed
host. No comparable old image was run under the new fixture label.
The two Linux candidate samples also verified that the service
observed the saved PATH override from its private manifest. The macOS
fixture verified the effective PATH after its startup.

## Results

| Platform and condition | Worker count | Memory |
| --- | ---: | --- |
| Linux parent and child PSS | 2 in each run | 32.93 and 33.45 MiB, median 33.19 MiB |
| Linux stage-one managed PSS | 1 in each run | 13.48 and 13.71 MiB, median 13.60 MiB |
| macOS stage-one managed footprint | 1 in each run | 9.44 and 9.30 MiB, median 9.37 MiB |
| macOS stage-one managed RSS | 1 in each run | 20.22 and 20.08 MiB, median 20.15 MiB |

Linux steady PSS decreased by **19.59 MiB** (59%) in this fixture.
The [initial macOS survey](single-process-worker.md#results) reported
approximately 17.3 MiB after adding the old host and delivery child's
separately measured footprints. That reading came from a different
machine and workload and is context only.

Both Linux and both macOS stage-one trials durably accepted a synthetic
hook while their Server was stopped and retained exactly one spool file
with its ID across Worker restart. The isolated Linux application tests
replayed two accepted Receipts across Server and Worker replacement,
recorded one Ledger Event each, and refused any unexpected provider
input offer in that fixture. The legacy host status test checked that
install asks only for read-only state and never issues a manager action.
Its first macOS run failed before this assertion because it omitted the
private startup state directory. The fixture now uses the normal lock
and file preparation. The macOS LaunchAgent harness initially omitted
private startup logs and used a Linux-only peer metadata lookup.
Both harness defects were corrected before recording the samples. The
initial Linux focused test build still referenced the deleted host plan.
Its saved launch path assertions now exercise the owned-service manifest.
The converted late-evidence quarantine test caught an inverted rejection
flag in its fixture before the final 19-test hook Receipt run passed.

The synthetic service probe checks intact local spool evidence. It
does not qualify overlapping native direct attempts in real windows.
Three existing direct-reconciliation hazards were reported separately:
an unknown offer crossing to a new conversation, saved evidence
racing input, and an unavailable Codex endpoint remaining unobserved
until reconnect. These are not product fixes in stage one. PostgreSQL
integration and in-place replacement timing were outside this stage.

Production source including locales changed by **+252 / −2,774** lines
relative to the base, excluding dedicated test files and including inline tests. The stage
keeps a read-only legacy status client and removes the child runtime
and parent Receipt forwarding. Dedicated tests for the removed IPC
and supervisor are retired. The active Receipt, restart and ownership
checks remain on the supported paths.

## Decision

The initial trial held stage-one deployment behind live replacement
because new hooks could arrive while the socket was absent. The
[restart intake follow-up](#restart-intake-decision) supersedes that
decision for stage one.

## Reversal

The single-process implementation in `7575e6b8` was reverted by
`57301d8f` to restore the managed parent and delivery child. The measurements in
this record describe the withdrawn implementation.

## Revisit conditions

The [in-place replacement trial](in-place-worker-exec.md) owns
same-PID exec, peak memory and Receipt reconciliation across a failed
replacement.


## Restart intake follow-up preregistration

Compare a short retry on pre-write connection failure and an OS-owned
listener. Use a private Unix socket and a disposable service under
systemd or launchd. Each arm runs twenty service restarts. After the
old process stops, submit six unique hooks and check whether each
receives one durable ACK within 900 ms and has one stored record.
The receiver persists records before acknowledging. Use the same
frames, deadline, storage and manager stop in both arms. For the retry
arm use a 25 ms interval and request start after a 50 ms gap. For the
manager listener let queued connections activate the next receiver.
On macOS let the running fixture age past launchd's default spawn
throttle before each deliberate restart.

Use the thinner mechanism only if all in-budget hooks are accepted
without duplicate records on both operating systems. Keep this
transport fixture distinct from the production Worker, server, and
provider identity checks. The earlier same-PID prototype remains a
separate record. A hook connecting after the old process stops tests
new intake during the gap.

For the delivery comparison, keep the Server and seated CLI at
`3cfca80d345d2c50b3c42cec85b799571769927e`. Compare a fresh launch of the
managed Worker at that revision with a fresh launch of the integrated
single-process Worker. Run the same isolated Linux Codex, Herdr and
loopback fixture in the shared queue. Assign each arm its own SQLite
Ledger in shared memory. After three warm-ups per arm, collect 100
samples each of Message, Task and Report, from CLI invocation to model
pickup. Repeat the baseline and candidate to bound within-version
variation, using A/A/B/B/A order. Report p50, p95, and p99. Count RPCs,
write calls, and decoded Event rows separately in ten Message samples
per Worker, with instrumentation outside the latency cohorts. Treat a
missing or repeated fixture marker as a failure and keep the failed
cohort's output. Treat a latency change inside the repeated baseline's
spread as inconclusive.

## Restart intake conditions

Run `cargo xtask experiment single-worker-stage1-restart retry 20` and
then run the same command with `manager 20`. The macOS Rust fixture
uses launchd’s listening descriptor through its inetd compatibility option. It uses a disposable Linux user unit or macOS user
LaunchAgent. Linux paced trials waited 2.2 seconds with the service up
before each stop. macOS waited for eleven seconds of service age when
the age was under one minute. An isolated receiver appends and syncs
each line before sending its ACK. It uses neither a production Worker
nor a production spool or Ledger. The published harness combines the
successful Linux pacing and macOS descriptor checks.

The retry arm models
`apps/worker/src/delivery.rs:7596` at `865d44df5e` and the manager arm
uses conditional descriptor adoption. Each comparison varies the
listener's owner and how the receiver is started. This measures the
service restart gap and local transport. System load variation and
same-arm repeatability for the paced cohorts are unmeasured.

## Restart intake results

| Platform | Intake | Restarts | Saved / sent | Duplicates | p50 / p95 / p99 | Max |
| --- | --- | ---: | ---: | ---: | --- | ---: |
| Linux | Hook retry | 20 | 120 / 120 | 0 | 153.98 / 206.27 / 242.87 ms | 243.38 ms |
| Linux | OS listener | 20 | 120 / 120 | 0 | 103.75 / 137.12 / 193.85 ms | 195.70 ms |
| macOS | Hook retry | 20 | 120 / 120 | 0 | 227.44 / 267.30 / 282.52 ms | 283.04 ms |
| macOS | OS listener | 20 | 120 / 120 | 0 | 106.63 / 121.23 / 152.19 ms | 152.31 ms |

Wait times are descriptive and depend on service manager scheduling.
The [per-restart records](single-worker-stage1-restart.jsonl) contain
each ACK and its duration. The SHA-256 is
`47fb6128d2dd546ef75956b62caaa10bd4dcdcb754c3b5728d6c72584b356369`.
The unpaced Linux attempt passed twenty retry cycles and stopped after
four manager cycles when systemd hit its start limit. Two initial macOS
manager runs stopped before recording a cycle when the fixture compared
the descriptor's reported path with the configured path. The final
fixture checks the descriptor family and the socket at the configured
endpoint. The measured hooks connect to that endpoint and require
their matching stored records.

The product retry adds 31 lines and removes 11 before tests, including
explicit release of the listener lock after socket cleanup. The
activation alternative only exists in the fixture. Its receiver and
manager integration occupy about 90 lines within the 198-line combined
harness. Product detection and service lifecycle changes for activation
were estimated at 100–200 lines and were not implemented.

## Restart intake decision

Use the bounded retry. Both transports preserved every hook in the
completed service trials. A connected hook keeps the existing one-write
path. A hook that encounters a missing socket with an owned
`receipt.lock` may reconnect within its existing 900 ms deadline.
After writing starts, it does not resend on an ambiguous failure.
Deployment still depends on the product delivery comparison and the
existing managed Claude reconnect boundary. An outage that exceeds the
hook deadline can still lose an unaccepted Receipt.

## Delivery follow-up conditions

The comparison used Linux x86-64, a Ryzen 9 9955HX, and Rust 1.100.1
release builds under the shared queue. SQLite lived in shared memory.
The proxy used the real Codex app-server and an isolated model response
fixture. The only executable that varied in a pair was the Worker.
The baseline was `3cfca80d345d2c50b3c42cec85b799571769927e` and the
single-process Worker was `865d44df5eea1050245b45416f989094f1892417`.
The completed branch also merges `cf52b469`, whose notice and observer
fixes are outside the measured revisions. The integration is verified
separately.

Keep the tracing cohort separate from wall time. Count all Azami RPC
requests at Server admission. Count provider and Codex RPCs by method.
Use Linux `strace` for writes and sync calls across the CLI, Worker and
Server, including their diagnostics and descendants. The history probe
counts the Event rows passed to the SQL history decoder. The trace
window can include background work and completion from the preceding
warm-up. Auditing the two Codex rollouts distinguishes the Message
body at the recipient from an existing status notice at the sender.

The first wall run accepted the first appearance of a sample marker,
which could be in the sender's unconfirmed-delivery notice. It was
stopped during the second baseline. The corrected same-binary comparison
waits for the original Message, Task or Report prompt at the model.
The count window remains valid for its separate syscall and RPC
comparison. An older history parser looked for a Codex event kind the
fixture did not emit. The corrected parser checks the native user
entries and distinguishes their conversation and prompt type.

## Delivery work per Message

| Observed operation | Managed Worker | Single process |
| --- | ---: | ---: |
| Server RPCs, including one heartbeat per cohort | 8.3 | 8.1 |
| Provider RPCs | 10.3 | 10.4 |
| Codex queue additions | 2.1 | 2.1 |
| CLI / Worker / Server write syscalls | 12.1 / 86.4 / 324.3 | 12.9 / 81.5 / 328.4 |
| Total write syscalls | 422.8 | 422.8 |
| File sync syscalls | 45.5 | 43.5 |
| SQL Event rows decoded during the cohort | 0 | 0 |

Each arm sent ten counted Messages and received every original in the
target conversation exactly once. Each also received ten
unconfirmed-delivery notices in the sender conversation. These are
existing notices in this fixture. The extra provider RPC and
extra Worker process invocation occurred once over ten Messages. The
total write count matched, while the attribution by process shifted.
These instrumented observations measure operation counts. They do not
establish a timing advantage or a bound on background work.

## Delivery timing results

Each row contains 100 samples per operation. Values are p50, p95, and
p99 in milliseconds from CLI invocation to pickup of the original
prompt by the isolated model. One-minute load at cohort entry was
6.70–8.49. The shared machine ran other work during the series.

| Cohort | Message | Task | Report |
| --- | --- | --- | --- |
| Managed A1 | 149.12 / 665.88 / 1459.84 | 129.81 / 402.57 / 445.82 | 125.96 / 436.15 / 851.31 |
| Managed A2 | 186.68 / 476.28 / 557.00 | 167.88 / 277.12 / 355.05 | 142.65 / 313.94 / 368.66 |
| Single B1 | 107.63 / 146.67 / 197.93 | 113.97 / 143.65 / 174.17 | 114.23 / 149.53 / 203.04 |
| Single B2 | 106.50 / 236.84 / 391.42 | 120.34 / 196.52 / 246.20 | 115.05 / 173.95 / 201.41 |
| Managed A3 | 197.72 / 705.73 / 1859.04 | 169.09 / 379.26 / 682.61 | 136.59 / 419.69 / 822.39 |

The two single-process cohorts had lower measured latency at all three
percentiles for each operation. Baseline spread and shared load limit
attribution to the Worker change. Across all cohorts, native histories
contained 1,500 original prompts, with zero missing, repeated, or
misrouted prompts. The sender notices were classified separately. One
Codex shutdown command stalled after its cohort finished. The isolated
fixture's daemon and shutdown command were stopped before the next arm.

The [sample and operation records](single-worker-stage1-delivery.jsonl)
include the excluded first-marker samples and the corrected history
audit. Their SHA-256 is
`938d89f5a2adfbca3d9125e348ba6dbb0db074d983caed73a88277ff91541637`.
Binary SHA-256 values were
`a090e4b4dc6f3b7808959dc772c7bc2d46cacbcf8485f6d8394f8de2916ddf72`
for the baseline,
`db7a05fec62caa54baa310d05f5458903a66fb9bfb68cb0ae191ed9e7563af27`
for the candidate, and
`7dfeecff3586cd0a35dfc84b81ddeacb31b1be205be819558e6a13d6941c3c94`
for the traced Server. The trace probes were at
`apps/server/src/lib.rs:281` and `packages/storage/src/ledger.rs:5547`.
The raw trace, model fixture and native histories are available from
the maintainers on request using archive SHA-256
`8f6119f4dae2f6f965b87e32238fd5c60628891478b0c8567ced46e7d7a121ec`.

## Installed Worker restart follow-up

Exercise the adopted retry with the actual release-profile Worker at
`9757bac870ea4dccf7204697b37da547889671a0` on the same Linux and macOS
roles, using a disposable systemd user unit and LaunchAgent. Enroll
against a disposable Server, then stop it so the local spool retains
the evidence. On each restart, wait for the old socket to disappear,
start one real hook with a unique synthetic Receipt reference, and
request startup 50 ms later. Count the hook diagnostic and the stored
records. Verify that each replacement uses the original enrollment.
Linux leaves the service up for 2.2 seconds between stops. The first
macOS harness stopped at its socket absence assertion because bootout
returned before socket cleanup. The repeat waited for socket removal.

| Platform | Restarts | Stored / sent | Duplicates | p50 / p95 / max |
| --- | ---: | ---: | ---: | --- |
| Linux | 20 | 20 / 20 | 0 | 111.00 / 163.60 / 194.80 ms |
| macOS | 20 | 20 / 20 | 0 | 512.55 / 556.20 / 579.10 ms |

Both runs exited successfully with exactly 20 spool files. The Server
was offline during the restarts, so this trial measures durable local
intake. This build used the owned receipt lock file as its retry signal.
The reviewed release uses a marker lock held by the managed restart
command. A separate invocation of the earlier hook with no Worker and no
lock file returned in 25.4 ms on Linux and 8.0 ms on macOS. With an owned
lock file and no Worker throughout the deadline, it timed out before
sending in 906.5 ms and 910.8 ms, respectively, including process
startup. Each no-Worker check was run once per platform. These times
depend on service manager and process scheduling.

The [restart and offline observations](single-worker-stage1-real-restarts.jsonl)
have SHA-256
`cc05b2ee997d1ced8da36520f54ca2c04ac2634fcccc988eef7daf9c32ccc91d`.
The maintainers can retrieve the harness and full logs using archive
SHA-256 `14a2cd5ab7173172590b1145da7fc6a296db5a27b2684784d973f63e81db950c`.
The [service guide](../../worker-service.md#receipt-during-a-worker-outage)
describes how to check the original Message when a Receipt times out.
