# GitHub Actions Rust cache policy

## Question and criteria

A shared Rust cache key with restore-only pull request jobs may reduce
the check job's elapsed time. Compare the job-derived key and current
save policy with a stable shared key and restricted saves. Leave
workspace target caching disabled and keep the check commands, toolchain
and test cases fixed.

The first hosted trial could not provide `instructions:u`. The hosted
comparison therefore uses job wall time as the primary metric and
reports cache match classes and restored bytes alongside it. Local
compile and link experiments continue to use retired user instructions.
Freeze the largest absolute within-pair wall difference across three
same-state A/A pairs before starting A/B. Require both warm AB and BA
pairs to improve by more than the warm A/A bound, with equivalent
check outcomes.

## Conditions and workload

Source baseline `3523ff810691f440b15ca69623ddcdb660dc94c2`.
Workflow trial revision `6c417347985468bcd330210a0d56c60b6dd20dad`.
The measurement workflow used the existing manually dispatched workflow
path on a temporary measurement branch. It runs the standard Linux
check job, including `cargo xtask check --postgres`, with two logical
CPUs on runner image `ubuntu26 20261129.15.1`. Each cold trial uses a
fresh measurement-specific prefix and requires zero restored bytes from
both Rust cache and sccache. The warm comparison uses exact hits within
the measurement ref.

## Completed cold trials

Job wall time is the runner job's completion time minus its start time.
Active check time is the elapsed time reported by the workspace check
step. All six completed trials ran the same 60 workspace cases and
the same separately selected PostgreSQL case.

| Sample | Job wall (s) | Active check (s) | Rust cache restore | sccache restore |
| --- | ---: | ---: | --- | --- |
| [A/A 1a](https://github.com/Miraius-LLC/azami/actions/runs/47758639695) | 400 | 360 | Miss, 0 bytes | Miss, 0 bytes |
| [A/A 1b](https://github.com/Miraius-LLC/azami/actions/runs/47761616901) | 428 | 385 | Miss, 0 bytes | Miss, 0 bytes |
| [A/A 2a](https://github.com/Miraius-LLC/azami/actions/runs/47763976404) | 395 | 357 | Miss, 0 bytes | Miss, 0 bytes |
| [A/A 2b](https://github.com/Miraius-LLC/azami/actions/runs/47790078319) | 321 | 276 | Miss, 0 bytes | Miss, 0 bytes |
| [A/A 3a](https://github.com/Miraius-LLC/azami/actions/runs/47793866575) | 312 | 259 | Miss, 0 bytes | Miss, 0 bytes |
| [A/A 3b](https://github.com/Miraius-LLC/azami/actions/runs/47796798267) | 382 | 337 | Miss, 0 bytes | Miss, 0 bytes |

The three observed pair differences were 28, 74, and 70 seconds.
The Rust and sccache restores were all misses. A follow-up audit found
that the separate Bun setup step restored its tool cache in four of
six trials. The 74-second maximum describes mixed Bun-cache conditions.
Only the warm comparison informs the decision.

## Warm baseline observations

Both cache arms were seeded on the measurement ref. The warm baseline
restored 49,962,231 bytes of Bun tools, 89,208,559 bytes of Rust cache,
and 468,485,238 bytes of sccache in each of the six validated trials.
Rust cache and sccache matched their full keys. Runner identity and
passing test identities remained constant.

| Sample | Job wall (s) |
| --- | ---: |
| [A/A 1a](https://github.com/Miraius-LLC/azami/actions/runs/47812360143) | 135 |
| [A/A 1b](https://github.com/Miraius-LLC/azami/actions/runs/47814424104) | 145 |
| [A/A 2a](https://github.com/Miraius-LLC/azami/actions/runs/47818514606) | 139 |
| [A/A 2b](https://github.com/Miraius-LLC/azami/actions/runs/47821647021) | 142 |
| [A/A 3a](https://github.com/Miraius-LLC/azami/actions/runs/47824705650) | 137 |
| [A/A 3b](https://github.com/Miraius-LLC/azami/actions/runs/47826958413) | 122 |

The warm pair differences were 10, 3, and 15 seconds. The warm A/A
bound was fixed at 15 seconds before A/B. Both comparison pairs must
show more than 15 seconds of improvement to meet the adoption criterion.

## Warm comparison

The first AB baseline completed in 148 seconds with exact Rust and
sccache hits. The [first shared-key run](https://github.com/Miraius-LLC/azami/actions/runs/47831804140)
completed in 306 seconds and passed the checks, but restored no sccache archive. Its Rust cache and
Bun tool archive did restore. The previously recorded B sccache key
was no longer present on the measurement ref. The reason is
unverified. Exclude this trial from paired warm comparisons and retain
it as an observation about a compiler-cache miss. The existing
Rust archive stayed in place while the compiler cache was seeded again.

| Order | Arm | Run | Job wall (s) | Rust restored (bytes) | sccache restored (bytes) |
| --- | --- | --- | ---: | ---: | ---: |
| AB | A | [Baseline](https://github.com/Miraius-LLC/azami/actions/runs/47829343482) | 148 | 89,208,559 | 468,485,238 |
| AB | B | [Shared key, retry](https://github.com/Miraius-LLC/azami/actions/runs/47840399227) | 173 | 89,204,578 | 468,467,480 |
| BA | B | [Shared key](https://github.com/Miraius-LLC/azami/actions/runs/47843426845) | 139 | 89,204,578 | 468,467,480 |
| BA | A | [Baseline](https://github.com/Miraius-LLC/azami/actions/runs/47846061199) | 139 | 89,208,559 | 468,485,238 |

All four retained runs restored 49,962,231 bytes of Bun tools and hit
the full Rust and sccache keys. The shared arm logged `save-if: false`.
The shared arm was 25 seconds slower in AB and tied in BA.

## Decision

Decline the shared-key and restricted-save change for this release.
Neither pair cleared the 15-second warm A/A bound, and the retained
runs executed the same 60 workspace tests and the same PostgreSQL
test. The experiment compared exact hits on a measurement ref.
The main-branch producer was represented by a seed run on that ref.
Default-branch and pull-request cache hit rates were unmeasured.

Twenty manual dispatches completed. They covered six cold baselines,
six warm baselines, the two original seed runs, four retained warm
comparisons, the excluded cache-miss run, and one reseed. After the
final run, the remote measurement branch and its five remaining
measurement archives were deleted. The archive list for that ref was
empty before the branch was deleted.
