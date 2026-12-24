+++
[[trials]]
date = "2026-12-15"
topic = "cli"
trial_kind = "latency"
title = "Hold Task wait in the Server and return the matching Report body"
status = "Stopped"
reason = "One idle Task increased from 7 to 9 batch RPCs and from 39 to 47 SQL exchanges in 15 seconds."
revisit_when = "Repeat the same idle workload without the duplicate startup and deadline reads, then qualify latency and CPU."
anchor = "original-implementation"

[[trials]]
date = "2026-12-15"
topic = "cli"
trial_kind = "latency"
title = "Start the five-second Task wait hold with its first snapshot"
status = "On hold"
reason = "The fixed-hold candidate passed the four idle count comparisons; the original latency tail gate remains unmeasured."
revisit_when = "Run the registered ten-pair latency and CPU qualification with the same bounds and authority checks."
anchor = "fixed-hold-follow-up"
+++

# Held Task wait

> Historical fixture source at `0f062f052`: [`docs/experiments/cli/held-task-wait-fixture`](https://github.com/Miraius-LLC/azami/tree/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/cli/held-task-wait-fixture).

<a id="original-implementation"></a>

## Preregistration

This trial follows the [controlled-clock Task wait record](task-wait-backoff.md)
and the Formation hot-path Report wait fixture (research commits
`b76a0eda` and `1642d535`). The factor is replacing paced short reads with
a Team-local commit wake for at most 16 Tasks and returning the exact Report
body in the same invocation. Compare `1b0e5177` with `5ed9b393`, using the
same [instrumentation](https://github.com/Miraius-LLC/azami/blob/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/cli/held-task-wait-fixture/instrument.ts) and
[scenario](../held-task-wait-fixture/scenario.rs) in disposable source copies.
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

The [runner](https://github.com/Miraius-LLC/azami/blob/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/cli/held-task-wait-fixture/run.sh) records platform, load,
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

Disposable PostgreSQL 19.0, direct HTTP on the same host, one in-process
Server with real CLI children and a synthetic Worker and pane provider.
The machine was a shared macOS arm64 development host with 18 logical
CPUs and 64 GiB memory. The journals record Rust 1.100.1, binary digests,
and load averages. Caches were warm after the common setup. No quiet
reservation, remote provider, or live Ledger was used.

To reproduce, extract both pinned revisions with `git archive` to separate
temporary directories. Run `bun instrument.ts` from each extracted root
with its absolute script path, adding `--candidate` for the second. Build
with `cargo test --locked -p azami --test cli_smoke --no-run` in each
checkout. Pass the two emitted test executable paths as `BASE_TEST` and
`CANDIDATE_TEST` to `sh run.sh`, along with `PG_SERVER_BIN`,
`PG_CLIENT_BIN`, and an unused `EVIDENCE` directory. Each built test
uses the matching CLI path baked into that test build. For the diagnostic
pass, use `WARMUPS=0 AA_PAIRS=0 PAIRS=1` and the cohort names in the
journal. The idle screen used one warm-up, one A/A pair and one A/B pair.
The original count case used the same idle scenario in the final harness.

## Results

Targets are the CLI batch loop at `apps/azami/src/main.rs:3239`,
the held read at `apps/server/src/workers/formation_entry.rs:1180`, and
the post-commit publication in `apps/server/src/run_commands.rs:1007`.
Candidate size is 359 added and 114 removed product Rust lines,
excluding tests and generated bindings. This includes moving the
existing CLI retry path so that metadata and body share one reader.
There is no extra read command in the success path, periodic server
poll, database listener, or durable subscription.

### Resource gate

| Targets | Baseline batch RPCs | Candidate batch RPCs | Baseline SQL exchanges | Candidate SQL exchanges |
| --- | ---: | ---: | ---: | ---: |
| 1 | 7 | 9 | 39 | 47 |
| 8 | 4 | 6 | 27 | 35 |
| 9 | 8 | 6 | 43 | 35 |
| 12 | 8 | 6 | 43 | 35 |

For one idle target the two baseline A/A values and the baseline A/B
value were identical. The candidate increased the number of idle
reads by two in both its warm-up and its measured arm. The two
incremental batches account for eight SQL exchanges. The first idle
hold takes a new snapshot after the initial short sweep. The CLI can
also shorten a hold near the deadline, start the next read, and then
expire while pacing. These are code paths capable of the extra
queries; the fixture counts calls without attributing each extra
query to a specific branch.

For a Result already available at the first read, the PostgreSQL
contract fixture measured 24 SQL exchanges with the selected body.
The baseline wait's 15 plus the separate read's 20 total 35. The
continuation case with its body used 28. An interrupted empty wait
before the next RPC used 15 on either revision. That one-sweep count
does not describe the 15-second measurement.

### Time to the matched body

| Cohort | Baseline, ms | Candidate, ms |
| --- | ---: | ---: |
| 1 Task | 5014.2 | 6.2 |
| 8 Tasks | 4998.8 | 6.5 |
| 9 Tasks | 5025.9 | 6.8 |
| 12 Tasks | 5005.6 | 5.7 |
| 12 Tasks, commit immediately before the next batch | 27.5 | 9.5 |

Baseline includes a separate CLI body read. The race gate holds the
next batch before its subscription (candidate) or read (baseline); it
releases only after the final Task's Result write succeeds. Both arms
verified the final Task and Report. These elapsed times depend on the
machine and the selected point in the sweep. One pair per row cannot
estimate a p95 or p99 or establish the noise margin.

With 40 unrelated Progress writes on the same Team, the baseline used
180 CPU ms over 2.14 s and the candidate used 190 CPU ms over 2.11 s.
This includes fixture work and a 10 ms measurement step. The one-step
difference cannot establish an effect outside A/A spread. The targeted
Result took 2880.3 versus 7.0 ms in this same pair.

### Attempts and originals

| Journal | SHA-256 | Disposition |
| --- | --- | --- |
| [Uninstrumented setup](../held-task-wait-fixture/setup-no-probes.txt) | `81c21873f69cd28014e3f8905d271f87b5e3f31918694993fbd651849cc5f15d` | The temporary checkout did not apply the instrumentation under the original tool invocation. All 60 cases entered the contract fixture without its other database URLs. No elapsed sample was used. |
| [Short unary setting](../held-task-wait-fixture/short-unary-stopped.txt) | `4b3264c7efe55f82a48afab4928d973192d11c32c34bb5f0d85e7c8867d233ba` | Stopped with the inherited 1,200 ms unary budget. The one-target pair completed. The baseline eight-target fixture deadline expired before the final poll in two attempts. |
| [Idle screen](../held-task-wait-fixture/idle-screen.txt) | `50daadc00689d353415829e43014cd850098c414375cc713ac8ce4ea1c483c4b` | Completed all six idle samples. Stopped the next warm-up after the idle count gate failed. |
| [Diagnostic matrix](../held-task-wait-fixture/diagnostic.txt) | `72bdac743230f8da5c697c57e24c1dd4a716c828fd65e7d63c72b8f5771890c4` | One A/B pair per cohort after the stop decision. |

The first instrumented build also caught a missing qualifier on the
fixture's asynchronous sleep. The setup compiler log is retained locally
with SHA-256
`43e84845fc3054d066648ce8d6df4f11a0a05a3359ad6c9a9aed2105c7ca9add`.
The numeric journals preserve sample records and exit states. Build
outputs, disposable checkout copies and full logs stay outside the repo.
The final instrument, scenario and runner SHA-256 digests are
`c602b91cac0416f2de55f85a6b4e4e8c89918bab213b1975e5ae698c94a03693`,
`410e3d958bd6b16f40d8c1658570767c09745a587befe610e8f405a8f0f81594`, and
`d7ad2e3cf1fba7b06c6c4255c6f37367e898d3c1851e4b6197785597c4b34893`.
All experiment PostgreSQL clusters were stopped after exit.

## Decision

Stopped. Keep this candidate off develop. It reduced observed time from
Report commit to the matching body and reduced the sum of SQL exchanges
needed to obtain an already-recorded Result body. One idle waiter used
two more batch RPCs and eight more SQL exchanges over 15 seconds, which
fails the preregistered idle limit. The ten-pair percentile series,
32-waiter capacity test and direct TLS measurements were not run.

## Revisit conditions

Use one held snapshot before the first idle interval, and let the
overall deadline end the last request at its original boundary.
Test the same 15-second one-target fixture before increasing the
sample matrix. Require at most seven batch RPCs and 39 SQL exchanges
at that input, with unchanged Report authorization, exact match,
cursor recovery and drain. Then run the registered count, load and
ten-pair latency matrix and apply the original 500 ms p95 ceiling.

<a id="fixed-hold-follow-up"></a>

## Fixed-hold follow-up preregistration

The idle screen did not measure individual hold durations. Repeat it
with numeric RPC timestamps, requested hold durations and wait
preparation counts. Compare the same 15-second waits and body checks
on the base and stopped candidate, then test a fixed-duration candidate
if the extra reads are avoidable. The first eligible request should
combine the initial snapshot with the bounded hold. On expiry the next
snapshot is immediate. The original CLI deadline must end the last
request without starting another read to make room for its reply.
When the configured unary budget cannot fit five seconds, use paced
short reads with the existing delays. Test the default budget and
verify short-unary behavior in the existing contract fixture.

Preserve the 1, 8, 9 and 12 targets, loopback PostgreSQL, Report body
boundary, original thresholds and reproducible counts. First use the
one-target timestamped screen to determine the cause. For the follow-up
diagnostic comparisons use one pair per cohort and preserve them as
point observations. They cannot satisfy the original tail gate.

### Fixed-hold conditions and result

The stopped candidate's [timestamped screen](../held-task-wait-fixture/pacing-original.txt)
repeated 9 batch RPCs and 47 SQL exchanges. It prepared its reader once.
At approximately 22 and 25 ms it sent two snapshots, the first with
no hold and the second with a 250 ms hold. It kept the previous 500,
1,000, 2,000 and 4,000 ms startup intervals. At 12.80 seconds it requested only 2,112 ms after the client reserved
room for a response.
That shortened hold returned and permitted another empty read at
about 14.92 seconds. Those two reads account for the measured excess
over the paced baseline. The clock-controlled regression failed on
the stopped candidate and passed after the fix.

Candidate `f58d6f5d` holds on the initial authorized snapshot and uses
the same five-second duration on subsequent idle sweeps. The overall
deadline cancels the final outstanding read. The configured unary
budget can instead select the existing paced short reads. The
one-target run prepared one reader and sent three 5,000 ms batches
at about 14, 5,019 and 10,022 ms.

Use base `1b0e5177` and candidate `f58d6f5d` with the same local
PostgreSQL and two-pane fixture. For the fixed arm add `--fixed-hold`
to the instrumentation command and set `AZAMI_FIXED_HOLD=1`. Apply
[pacing telemetry](https://github.com/Miraius-LLC/azami/blob/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/cli/held-task-wait-fixture/pacing.ts) to both source
copies, passing `--candidate` on the candidate. Its timing starts
after the second full-duration batch begins. For the race, the gate
holds that second batch before subscription. The first diagnostic
build failed because the base lacks the hold field. The probe now
records zero on the base and reads the field on the candidate.

| Tasks | Base batch RPCs | Fixed batch RPCs | Base SQL exchanges | Fixed SQL exchanges | Base commit-to-body, ms | Fixed commit-to-body, ms |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 7 | 3 | 39 | 23 | 5001.6 | 4.3 |
| 8 | 4 | 3 | 27 | 23 | 5007.3 | 4.2 |
| 9 | 8 | 3 | 43 | 23 | 5017.6 | 8.5 |
| 12 | 8 | 3 | 43 | 23 | 4990.9 | 6.6 |

With a commit before the next subscription for the last of 12 Tasks,
both arms found the selected body in 32.7 versus 10.7 ms. With 40
unrelated Progress writes, the Server fixture process used 160 versus
210 CPU ms. The 50 ms increase is from a single pair without a CPU A/A
comparison. Timing and CPU results are diagnostic and machine-dependent. The
RPC and SQL counts are measured for these fixed inputs.

[Original pacing journal](../held-task-wait-fixture/pacing-original.txt)
SHA-256 `0b0ae677a5b460c9db6e0ba9b7ace6d7f834b42df1f8d0f889e33f4cd32ad862`.
[Fixed pacing journal](../held-task-wait-fixture/pacing-fixed.txt)
SHA-256 `7ccf3e261d030300c58d72210d92f00b646d587e626bcd54325dd7f1b77753da`.
The journals include binary hashes, host shape, load and original numeric events. Both disposable PostgreSQL
clusters were stopped.

### Fixed-hold decision

On hold for coordinator review. The repaired candidate meets the
idle RPC and SQL limits in this comparison. The paired measurements
show a short commit-to-body delay. One pair per cohort cannot establish
p95, CPU variation, or performance under TLS and concurrent waiters.
Run the earlier ten-pair treatment with the corrected hold behavior
and same bounds and authority checks before making the adoption decision.
