+++
date = "2026-12-21"
topic = "worker"
trial_kind = "memory"
title = "Measure the managed single-process Worker"
status = "On hold"
reason = "Linux median Worker PSS fell from 33.19 to 13.60 MiB at stage one. Deployment waits for in-place replacement."
revisit_when = "Qualify stage-two in-place replacement with real delivery and Receipt reconciliation before deploying both stages."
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

Run the [stage-one fixture](single-worker-stage1.py) through the shared
queues. The [normalized output](single-worker-stage1.txt) identifies the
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

Stage-one behavior is ready for review. Hold deployment until stage two
qualifies live replacement. Initial conversion is a planned stop/start
after input and accepted Receipts have settled. The stage-one service
does not claim continuous Receipt intake for that conversion.

## Revisit conditions

Measure real Worker peak memory across exec, same-window recovery and
Receipt acceptance under load on Linux and macOS before deploying the
complete change. Repeat with the corrected direct-reconciliation
contract and include a case in which a prior native reply disappears.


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
`3cfca80d345d2c50b3c42cec85b799571927e`. Compare a fresh launch of the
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

Run [the service fixture](single-worker-stage1-restart.py) as
`python3 single-worker-stage1-restart.py retry 20` and then with
`manager 20`. It uses a disposable Linux user unit or macOS user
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
