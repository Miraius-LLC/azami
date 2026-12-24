+++
date = "2026-12-24"
topic = "cli"
trial_kind = "latency"
title = "Write and setup latency after the Herdr transport change"
status = "On hold"
reason = "Nine command forms have complete samples. Service timings are provisional pending a quiet host window."
revisit_when = "Finish at least ten warm samples per service form in a quiet host window, then use the same fixture for any change to a measured wait."
+++

# Write and setup latency after the Herdr transport change

> Historical fixture source at `0f062f052`: [`docs/experiments/cli/fixtures/writes-latency`](https://github.com/Miraius-LLC/azami/tree/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/cli/fixtures/writes-latency).

## Preregistration

Measure the process-launch-to-exit latency of release revision
`b806559427a68cc4d03e774b69ea46339edd4829` on macOS arm64. Use an
isolated PostgreSQL 19 Ledger by default, synthetic recipients and fresh
local configuration. Use the installed revision by copying the executable
to a private fixture. No routine service, credential store, provider
session, or Ledger participates.

Run commands serially. Keep the first sample separate, then record at least
20 warm observations for writes and at least 10 for expensive lifecycle
operations. Use nearest-rank p95; retain all failures and publish their
count. Record host load and build-process checks at each cohort boundary.
Discard runs that overlap a build by another member. Time the invocation
rather than the operator's think time; for interactive commands document
both the scripted input and which readiness signal ends the clock.
Review every p95 at or above 100 ms and classify measured phases
separately from source-derived explanations. This is an absolute
baseline without an A/B performance claim.

## Conditions

The macOS 27.3 host had 18 logical CPUs. The primary CLI was a copy of
the clean arm64 release. The Node and local service-facing cohorts used
the same optimized source with a dedicated launchd label. The service build exposes optional child
timings and its version stamp is different because of that overlay.
The database was PostgreSQL 19.0 in a disposable loopback container.
The qualification, setup, and cleanup for each case were outside the
clock, except for work performed by the measured command itself. The
probe applied the Worker reports to a real Server with a fresh Ledger
and supplied a synthetic Herdr socket on the published endpoint.
For Team close, a subscribed Worker acknowledged two actual direct
offers and the test checked their durable statuses. No external model
was called. The service fixtures require a protected-file credential
directory and use only their dedicated enrollment and launchd label.

- Formation commands are seated. Task write is a Result. Message
  write sends one small body to a Team member.
- Team close is the seated route with two recipients on a scripted
  subscriber. The existing notification deadline is exercised but
  successful confirmations normally end the wait early.
- Node add covers first service installation with an existing enrolled
  credential and a repeat add with an already running service.
  First-time credential enrollment with human approval and TLS is a
  separate scenario. Worker restart uses an aged service (11 seconds
  outside the sample). Node delete starts from a stopped Worker.
- Agent create uses a local-only Codex App Server fixture over a
  private PTY and sends `/exit` at the readiness line. Setup confirms
  the default Codex plan on a private PTY, with local skills and hooks
  but no Worker enrollment. Plugin install adds the bundled Herdr
  plugin to an empty local profile without a running Worker.

[Reproduction and evidence](../fixtures/writes-latency/README.md).
The evidence includes per-sample elapsed times, exits, phase rows and
one-minute, five-minute and fifteen-minute load averages. The process
monitor checked for Cargo, rustc and nextest at each cohort boundary
and once per second during collection.

## Results

Warm statistics use successful invocations, with failures reported
separately. An absent CLI subcommand has no sample. These are loopback
and local lifecycle measurements. Treat deployed HTTPS latency and human approval time as separate
measurement conditions.

| Command | First (ms) | Warm n | Failed | p50 (ms) | p95 (ms) | Warm range (ms) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Task create | 17.61 | 20 | 0 | 13.59 | 15.50 | 12.57–16.14 |
| Task write Result | 13.35 | 20 | 0 | 12.58 | 13.23 | 11.50–14.78 |
| Task cancel | 14.29 | 20 | 0 | 12.84 | 14.04 | 12.09–15.70 |
| Task close | 14.40 | 20 | 0 | 12.64 | 14.01 | 11.60–14.95 |
| Message write | 27.83 | 20 | 0 | 20.73 | 26.03 | 19.50–29.69 |
| Team close, subscribed | 66.69 | 10 | 0 | 39.94 | 45.98 | 34.46–45.98 |
| Node add, existing credential, service install | 308.25 | 3† | 0 | 286.98 | 295.72 | 282.20–295.72 |
| Node add, running service | 170.26 | 3† | 0 | 164.66 | 171.03 | 163.19–171.03 |
| Worker restart, aged | 324.84 | 3† | 0 | 321.26 | 327.08 | 321.00–327.08 |
| Worker stop | 170.96 | 3† | 0 | 160.64 | 175.75 | 153.94–175.75 |
| Node delete, stopped | 226.17 | 3† | 0 | 223.09 | 227.66 | 209.12–227.66 |
| Plugin install Herdr | 67.84 | 20 | 0 | 76.20 | 85.35 | 66.37–85.43 |
| Agent create Codex | 85.85 | 10 | 0 | 82.82 | 87.68 | 77.77–87.68 |
| Setup interactive | 51.73 | 10 | 0 | 44.77 | 46.24 | 43.73–46.24 |
| Server stop | — | 0 | — | — | — | — |
| Server restart | — | 0 | — | — | — | — |

† Provisional: three warm observations per service form are below the
registered sample minimum. The displayed service p95 is the maximum of
those three observations.

The pinned Server CLI exposes `start`, `show`, and `node`.
There are no CLI stop or restart forms. Those durations depend on
the deployment's process supervisor and need a separate fixture
and command definition.

In the below-threshold measurements, the close fixture received
20 successful notice acknowledgements during the 10 warm commands.
From CLI launch to the Worker seeing an offer averaged 27.26 ms,
and the acknowledgement RPC averaged 4.09 ms. Local Codex was
ready in 22.39 ms at the median, followed by 60.23 ms from the
scripted exit input to command exit. Setup showed the first screen
in 15.92 ms at the median, and took 28.82 ms from scripted apply
to exit. Successful setup samples wrote the intended skill and
hook files, and all plugin samples installed and enabled Herdr.
Plugin install used two launchctl inspections whose combined
median was 52.67 ms.

## Where the remaining time goes

The service trace measures launchctl from invocation through exit. It
includes the current CLI's 20 ms child-exit polling interval. The
remaining column is the median of each command's elapsed time minus
its own launchctl total. It includes local I/O and serialization,
non-launchctl children, and any network work. Those latter phases remain aggregated.

| Command form | Warm n | Launchctl calls | Launchctl median (ms) | Remaining median (ms) | Calls |
| --- | ---: | ---: | ---: | ---: | --- |
| Node add, existing credential, service install | 3† | 9 | 245.89 | 48.40 | print, print-disabled, bootstrap |
| Node add, running service | 3† | 3 | 78.20 | 86.08 | print, print-disabled |
| Worker restart, aged | 3† | 10 | 269.32 | 51.69 | print, kill, kickstart, print-disabled |
| Worker stop | 3† | 5 | 129.63 | 31.00 | print, kill, print-disabled |
| Node delete, stopped | 3† | 8 | 216.84 | 5.75 | print, bootout |

### Small changes to evaluate

- **Node add, first service install.** The CLI performs one
  `MemberCredentialExchange` against the isolated Server before publishing
  and bootstrapping the service. The new Worker subsequently connects on
  its own. The existing launchd ownership checks precede bootstrap, and
  later checks establish the PID and render the result. Carry forward
  the post-bootstrap validated job into the result if the same
  manager observation already contains the required identity. Keep
  bootstrap and the post-start check.
- **Node add, service already running.** The same one CLI RPC again
  validates the saved Worker credential. This branch has no bootstrap
  or restart, and still asks launchd for the present job twice and for
  the enabled state once. Reuse the verified job for rendering while
  the service action lock is held and no manager mutation has occurred.
  The remaining time also includes the management socket query and
  executable version probes. Retain the credential exchange.
- **Worker stop.** There is no Server RPC in the CLI stop path. It
  sends SIGTERM through launchctl, waits for the recorded process to
  stop, and reports the existing disabled/enabled state. Retain the
  stop confirmation and reuse its final already-validated job for
  rendering. A 100 ms sleep only occurs if the stop loop still sees
  a PID. Keep that interval until it is measured separately.
- **Worker restart.** There is no Server RPC in the CLI restart path.
  The stop/restart sequence includes SIGTERM, PID re-inspection,
  kickstart, and a PID check before the action result. Reduce
  duplicate inspections within each of these phases. Keep the
  observations across stop and start. The source also allows
  launchd's ten-second throttle on a rapid restart. The aged cohort
  does not measure that case. The
  [earlier rapid-restart diagnostic](cli-cutover-coverage.md#worker-restart-follow-up)
  located nearly all of that penalty in the actual kickstart child,
  so shaving CLI RPCs would not remove it.
- **Node delete, already stopped.** There is no Server RPC or
  SIGTERM in this fixture. The operation checks the local registration,
  detaches the job using bootout, verifies the job is absent and
  removes the saved registration. Reuse the initial validated
  stopped job in the checks immediately before bootout. Keep
  re-inspection after bootout and the local credential removal.

On macOS the shared child-handling opportunity is to replace the 20 ms
poll for `launchctl` exit with a child-exit notification within the
existing deadline, then measure the same cases. Both subprocess paths
use temporary output files to bound output, which can be preserved.
Also, for action responses the version formatter may run a selected
and a delivery executable with `--version`. The read-only status path
already reuses the Worker-supplied build when the inspected image
matches. Use that existing condition to test the same reuse for action
responses. This experiment measures neither change.

The relevant code is
[launchctl and service operations](../../../../apps/azami/src/worker_service.rs),
[saved registration reuse](../../../../apps/azami/src/code_enrollment/local.rs),
and [local deletion](../../../../apps/azami/src/worker_registration.rs).
The low-latency cohorts include two useful boundary checks. The close
fixture measured both the arrival of the offer and the acknowledgement
round trip, and both confirmations reached the Ledger. Agent create
measured local App Server readiness before its scripted exit, while
setup measured interactive readiness before its two scripted confirmations.

## Qualification and cleanup

The initial Task creation pilot lacked the required acceptance argument
and failed before issuing a valid Task. The first setup pilot reached
the UI but failed its skill step because the fixture's declared Codex
home did not yet exist. These cases were corrected in the fixture and
excluded from the baseline. A qualification series for Agent create
ran during a build and was likewise excluded. In another attempt the
load guard prevented three cohorts from starting because it found
concurrent build/test processes.

The full Node cohort and four shorter blocks overlapped Rust builds
or tests. The evidence includes their process monitor logs and omits
their latency samples. The first short block remained idle and
contributed one first and three warm invocations per service form.
The sample-by-sample gate next waited 90 seconds without finding an
idle window and ended before the first service command. Finish the
missing warm samples in a clean service cohort before interpreting its
p95 as the requested baseline.

| Included cohort | Load before (1 / 5 / 15 min) | Load after (1 / 5 / 15 min) |
| --- | --- | --- |
| Agent create | 3.89 / 5.33 / 3.32 | 3.89 / 5.33 / 3.32 |
| Setup | 2.88 / 4.98 / 3.26 | 2.88 / 4.98 / 3.26 |
| Plugin install | 2.88 / 4.98 / 3.26 | 2.73 / 4.91 / 3.24 |
| Formation writes and subscribed close | 2.73 / 4.91 / 3.24 | 2.91 / 4.91 / 3.25 |
| Node and Worker short block | 3.59 / 4.54 / 3.52 | 2.67 / 4.11 / 3.41 |

The fixture database containers and the dedicated LaunchAgent were
confirmed absent after the attempts. The release builds, diagnostic
logs and generated sample tables were retained as experiment evidence.
