+++
date = "2026-12-15"
topic = "cli"
trial_kind = "latency"
title = "Hold Task wait in the Server and return the matching Report body"
status = "In progress"
reason = "Compare held and paced reads before adopting the change."
+++

# Held Task wait

## Preregistration

This trial follows the [controlled-clock Task wait record](task-wait-backoff.md)
and the Formation hot-path Report wait fixture (research commits
`b76a0eda` and `1642d535`). The factor is replacing paced short reads with
a Team-local commit wake for at most 16 Tasks and returning the exact Report
body in the same invocation. Compare `1b0e5177` with `5ed9b393`, using the
same [instrumentation](held-task-wait-fixture/instrument.ts) and
[scenario](held-task-wait-fixture/scenario.rs) in disposable source copies.
The candidate and baseline are built independently in Cargo's test profile
and each runs with its own matching CLI and Server code.

Use direct loopback HTTP, a disposable PostgreSQL database per sample, the
Member CLI, two verified panes and one Team. The SQL trace is limited to
queries associated with command requests. For each target count (1, 8, 9,
12), wait for six complete empty sweeps, then commit a synthetic Result
for the last Task. The commit marker follows the common successful write.
Time to a matching wait body on the candidate and the separate matching
read exit on the baseline. The race cohort pauses the next batch RPC
before scope use and subscription, commits the last Task's Result, then
releases the batch. Verify matching Task, Report, kind and exact body.
Record p50, p95, p99 and ranges in milliseconds.

For idle samples use an overall deadline of 15 seconds and count batch
RPCs and traced SQL commands, adding implicit BEGIN for COMMIT or
ROLLBACK. Record 40 unrelated Progress writes in the same Team for the CPU
cohort. Sample cumulative fixture process CPU from `ps` before and after.
This includes the Server, fixture scheduling and tracing. It excludes
PostgreSQL and CLI child CPU. Use its quantization and A/A spread when
interpreting CPU and retain the timing as descriptive.

The [runner](held-task-wait-fixture/run.sh) records platform, load,
binary hashes, exit status and boundary marks. Run one warm-up per arm and
cohort, then ten A/A and ten alternate-order A/B pairs. Retain incomplete
samples with the reason. Run the first pair for every cohort as a screen,
and stop further sampling if that screen shows a correctness failure
or a repeatable count regression. Avoid compiling or running other owned
workloads during trials. The shared host is used at normal load.

Proceed only if capped-phase loopback p95 is at most 500 ms in every
matrix case and improves beyond A/A variation, idle RPC and SQL counts
are no higher, unrelated-Progress CPU stays within the greater of 10%
and A/A spread, and there are no incorrect bodies, cursor gaps or increased
drain duration. TLS and larger concurrency qualification need a representative
isolated environment. Do not extrapolate the test-profile numbers to release
builds or deployed servers.

### Screen correction and diagnostic pass

The initial setup ran uninstrumented binaries and could not produce a
comparison. A subsequent screen inherited the contract fixture's
1,200 ms unary setting. Preserve those attempts separately. Repeat the
idle screen with the normal unary setting on both sides. Its first
warm-up yielded 7 versus 9 wait batch RPCs and 39 versus 47 SQL
exchanges for one target. Complete the one-target idle A/A and A/B
screen to confirm the count before expanding any sampling.

Once the idle count gate fails, the remaining requested cohorts are
diagnostic. Run one A/B pair in each with no additional outer warm-up.
The fixture's shared setup still exercises eight Member commands before
each measurement. In the larger cohorts start after three full empty
sweeps, when the baseline delay is already five seconds. For one Task
observe six baseline sweeps and seven candidate sweeps. Use 45 seconds
for the overall fixture deadline on the timing cases so it cannot
cut off a final five-second poll after writing. The 15-second idle
cohort is unchanged. Give no percentile or noise-bound claim from one
sample per arm. Preserve attempted rows with failures.

## Conditions

Disposable PostgreSQL and in-process Server with real CLI children.
Environment and actual load are recorded in the sample journal.

## Results

Pending.

## Decision

In progress.

## Revisit conditions

Use the same bounds, target counts, commit position, exact body checks,
and idle Resource measurements when comparing another candidate.
