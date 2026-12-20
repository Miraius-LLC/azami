+++
date = "2026-12-15"
topic = "check"
trial_kind = "wall"
title = "Compare workspace check body time with one and four active checks"
status = "On hold"
reason = "Preregistered at the existing four-slot limit. Body time and queue wait are unmeasured."
revisit_when = "After the coordinator grants a quiet slot, run the pinned one-versus-four comparison before deciding whether to trial six slots."
+++

# Compare workspace check body time with one and four active checks

This record describes a planned trial and a fixture outside develop.

The selected baseline and candidate revisions are Unverified. Machine dependence and outcomes are Not measured. No timing original was produced.

## Preregistration

Does the Azami workspace check take longer when three other identical
checks are active? Establish the cost of contention at the current
four-slot limit to inform a separate decision to trial six slots. Hold
the slot limit, per-job limits and storage placement fixed. The historical
[admission measurements](workspace-check-latency-v0-0-1.md) separate
waiting from running. An earlier shared-check queue analysis on 2026-12-15 found 205 waits of at least 30 seconds
among 670 acquisitions, with a median of 8 minutes 53.167 seconds among
those 205. This motivates the comparison. Those observations combine
different jobs, input revisions and load.

- **Target.** Run `mise run check:shared` from the checkout root in both
  conditions. This enters the account queue and runs `cargo xtask check`
  ([entry point](../../../.config/mise.toml#L33)). On the managed Apple
  Silicon macOS check host, verify actual slot acquisition and record the
  queue tool build and effective settings. Use the current worker limits
  and the existing SSD-backed Azami check. Keep other performance changes,
  cache experiments and production operations out of the approved window.
- **Revisions and fixture.** The source for this plan is
  `5cd27629e3669e040f6098dcbb61257235250c54`. At the approved window,
  record one exact accepted `develop` SHA as both baseline and candidate
  before running either, along with the lockfile digest, tool versions,
  binaries, build profile, CPU and OS, swap and free disk. Prepare four
  separate clean checkouts of that SHA with private target and temporary
  directories. Use targets already warmed by ordinary verification at the
  chosen SHA. Reuse each lane's private warm target in both conditions. Verify
  dependency/cache state, the same Cargo and nextest limits, the expected
  stages, test identities, and pass/skip counts. The same
  environment and test configuration apply throughout.
- **Conditions.** A is one admitted check, with no other active heavy
  check. B is one wave of four independent admitted checks submitted
  together to the same four-slot queue. A B wave is valid when the four
  body starts fall within five seconds, all four overlap for at least
  80% of the shortest body, and no unrelated heavy check overlaps. Verify
  actual occupancy by run ID and body intervals. Treat the wave as one
  sample. Use its four-run median and the four raw values. Rotate the
  checkout for A so a faster local target cannot define all A observations.
- **Metrics.** Use the queue runner's `checkMs` as the check body duration.
  It spans acquisition through payload completion and includes runner
  overhead inside that interval. Join outer non-reused host completion
  and acquisition events by run ID, using their timestamps for observed
  occupancy and `lockWaitMs` for admission wait. Keep admission
  wait, body time and submission-to-completion elapsed time in separate
  columns. A timing-wave record also gives completion span and successful
  checks per minute. Record a per-stage breakdown where the existing
  check emits timestamps. Sample load, system memory free percentage, swap
  and available disk at 15-second intervals. Preserve exit, test totals,
  skips and failures. Retain raw logs, tool versions, run IDs, and SHA-256
  checksums. Publish sanitized per-run and per-wave data.
- **Sampling and budget.** Take one A/A pair and two A/B pairs, in order
  A/A, A/B, B/A, for six waves and twelve checks. Complete and inspect
  one wave before launching the next. Use an approved window of up to
  60 minutes, including waits and preflight, and reserve 12 minutes before
  starting any wave. Each wave has a 12-minute stop timer. The historical
  366-second local body observation suggests about 37 minutes for six
  waves at that speed, before contention and queue waits. Preserve stopped
  or invalid runs with reasons. One A/A pair is a limited noise check.
  Incomplete and inconsistent pairs are exploratory. Stop new starts
  on interference with regular work, new failures, loss of queue
  telemetry, memory pressure red, yellow with growing swap for one minute,
  or the preflight disk headroom floor. Record that floor before the
  first wave. Interrupt the current wave if these conditions pose a risk.
  Release only experiment-owned resources, and verify cleanup.
- **Interpretation.** Report both paired body-time differences in
  seconds and percent, the A/A absolute difference, all wave values,
  and the descriptive wait distribution with sample counts. Treat a
  slowdown as material in this screen when both pairs exceed the A/A
  difference and each is at least 10%. Require matching stages, test sets
  and successful exit across comparable samples. Report small or mixed effects as
  inconclusive. Material contention or resource pressure favors keeping
  four slots while diagnosing the bottleneck. A result within the
  threshold with stable resources can support considering a separate
  approved four-versus-six trial. A capacity decision needs measurements
  of representative mixed workloads and actual use of slots five and
  six, including waiting and throughput.

### Runbook for the approved window

Use the single-wave runner (restricted original) from the
first pinned checkout under `mise exec`. Set `RUNNER` to the absolute
path of the script in the checkout that contains this record. It uses the shared queue's
same `cargo xtask check` payload as `mise run check:shared` and requires
the queue tool to be present. Set `SHA` to the pinned full SHA, `LANE1`
through `LANE4` to the four absolute checkout paths, and `RESULTS` to
an existing private output directory outside those checkouts. Keep the
four existing per-checkout targets on the same SSD filesystem. Record
tool and compiler versions, free disk floor and the expected test counts.
Use the normal queue limits, and coordinate a window with no unrelated
checks or releases scheduled. Check the queue before each wave.

```sh
cd "$LANE1"
mise exec -- bun "$RUNNER" --approved "$SHA" "$RESULTS/aa-a1" "$LANE1"
mise exec -- bun "$RUNNER" --approved "$SHA" "$RESULTS/aa-a2" "$LANE2"
mise exec -- bun "$RUNNER" --approved "$SHA" "$RESULTS/ab-a" "$LANE3"
mise exec -- bun "$RUNNER" --approved "$SHA" "$RESULTS/ab-b" "$LANE1" "$LANE2" "$LANE3" "$LANE4"
mise exec -- bun "$RUNNER" --approved "$SHA" "$RESULTS/ba-b" "$LANE1" "$LANE2" "$LANE3" "$LANE4"
mise exec -- bun "$RUNNER" --approved "$SHA" "$RESULTS/ba-a" "$LANE4"
```

Run each line separately and inspect `wave.json`, the check logs and host
samples before proceeding. Ctrl+C terminates the wave through its queue
supervisors. The runner records per-child queue events, launch and
completion times, and the queue log before and after the wave. Keep
these records private. Identify each child in the queue log by matching
its `checkMs`, exit status, and completion timestamp within the
child's launch-to-exit interval, then require the same run ID's
acquisition to match `lockWaitMs`. Exclude ambiguous matches, unknown
occupancy and log rotation between snapshots. Validate the
acquisition-to-completion intervals against the registered overlap and
unrelated-work rules. The queue log is best effort, so verify the quiet
window independently. Check equivalent test outcomes in the raw check
logs. Extract the verified lane timings in milliseconds with:

```sh
jq -r '.results[] | select(.status == "fulfilled") | .value |
  [.label, .lockWaitMs, .checkMs, .totalMs] | @tsv' "$RESULTS/aa-a1/wave.json"
```

Record completed, stopped and invalid waves with original SHA-256
checksums. Retain host and check logs in private storage and publish
only sanitized values in the experiment record.

## Conditions

Planned for the managed Apple Silicon macOS check host. Actual revisions,
digests and machine conditions are pending the approved window. The
effect of four-way contention is specific to the measured host and load.

## Results

Not measured. No A/A pairs, A/B pairs, or timing originals exist yet.

The runner was built with Bun and exercised with a mock queue for one
lane, four lanes and a nonzero payload exit. The mock checked separate
body and wait fields and retention of the failure status. Live queue
admission, occupancy and run-ID matching remain unverified.

### Restricted fixture

The wave harness depends on local queue configuration. Ask the maintainers
for `shared-check-wave.ts` using SHA-256
`61410a9b24f6cd23aa57631ac6630354e840e5b4a04b6793408b9554753e32d3`.

## Decision

**On hold.** Await the coordinator's approval for the measurement
window. Slot capacity stays at four during this experiment.

## Revisit conditions

Run the pinned `mise run check:shared` comparison when approved. Require
the planned sample counts, equivalent checks, and measured occupancy.
Compare body time against the A/A spread and the 10% threshold before
considering a separate slot-capacity trial.
