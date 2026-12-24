# CI and test speed audit

Research as of 2026-12-15. The inspected revision was `16710fc`, the
tip of `origin/develop` at the time. This audit uses existing Actions runs
and one previously recorded local check. It starts no builds, tests or
workflow runs. The timings support priorities for investigation. They do
not estimate savings from an untested change.

## Observations

### GitHub Actions

The sample is the latest six successful develop pushes at the start of
the audit. All six have the same Rust workflow file. Durations in seconds
come from Actions job and step timestamps, rounded to whole seconds by
the API, with cache outcomes and compiler statistics from each job log.
Job time runs from job start through completion. Trigger-to-completion
also includes the time before runner start. Reproduce with
`gh run view RUN_ID --json jobs,createdAt,updatedAt,headSha,attempt`
and `gh run view RUN_ID --job JOB_ID --log` from this repository.

| Run ID | Commit | Trigger to finish | Docs / secrets job | Rust job | Workspace step | Cargo cache step | Compiler restore / save | sccache hits / misses |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 49333966758 | `16710fc` | 262 | 15 | 259 | 193 | 10 | 9 / 6 | 970 / 111 |
| 49324493823 | `c402ac5` | 315 | 16 | 309 | 226 | 12 | 11 / 6 | 983 / 97 |
| 49317181846 | `6f1ec9f` | 262 | 14 | 259 | 185 | 13 | 14 / 6 | 998 / 82 |
| 49311456795 | `da2100e` | 287 | 14 | 282 | 142 | 16 | 16 / 69 | 998 / 82 |
| 49296103593 | `c22db58` | 273 | 12 | 268 | 150 | 16 | 14 / 50 | 994 / 86 |
| 49288316194 | `9ff66ef` | 264 | 12 | 260 | 198 | 13 | 7 / 5 | 998 / 82 |

The docs and secrets job overlaps with Rust. Rust was on the critical
path in all six, starting 3–4 s after creation. PostgreSQL container setup
took 8–11 s, and database creation took at most 1 s. Release workflow
verification took 11–17 s, separate from the 142–226 s workspace step.
The post-job Cargo cache operation took 0–12 s. The sample excludes
failures from these ranges. An inspected earlier failure (run 49255860995)
failed an integration test during ordinary nextest, ended its workspace
step after 114 s and skipped compiler cache save. It is evidence of the
early failure path, with no attribution to flaky timing.

The latest Linux job (151810528626) ran on Ubuntu 26.04. Internal timings
below are diagnostic subdivisions of its 193 s workspace step. They use
Cargo's reported profile durations, nextest's suite elapsed time, and
log timestamps. A log interval can include nearby checks and overhead.

| Workspace stage | Observed seconds | Basis |
| --- | ---: | --- |
| PostgreSQL target preflight | 11.64 build | Cargo test-profile line. One preflight test passed in 0.005 s. |
| Workspace policy and CLI command surface | 31.38 combined | Preflight summary to command-surface completion. Includes checkout CLI build. No separate timer for that build. |
| Figures and OpenSpec | 0.82 combined | Command-surface completion to OpenSpec totals. All 51 items passed. |
| Formatting | Unavailable | No separate timestamp boundary. |
| Clippy | 26.74 | Cargo dev-profile line before workspace test build. |
| Ordinary nextest | 54.61 build + 47.24 suite | 830 passed and 35 skipped. |
| PostgreSQL adapter check | 16.93 | Its own timer includes two inventory calls and a 15.16 s suite with 27 passed. |
| Doc tests through workspace status | 1.54 combined | PostgreSQL timer output to the shell status line, including 0.13 s reported Cargo profile time. |

See [the develop workflow](https://github.com/Miraius-LLC/azami/blob/16710fc074904dc78c0eca5ce57a4614524c7282/.github/workflows/ci-develop.yml#L12),
[the Rust job](https://github.com/Miraius-LLC/azami/blob/16710fc074904dc78c0eca5ce57a4614524c7282/.github/workflows/ci.yml#L14), and
[the check order](../../xtask/src/main.rs#L89).

### What the caches show

- The mise tool cache, Cargo download cache, and sccache archive are
  separate. The Cargo action disables target caching. The compiler cache
  key uses OS, architecture, sccache version, toolchain file hash and
  checkout commit, with a fallback that drops the commit. The compiler
  wrapper is enabled inside the workspace step, with incremental
  compilation disabled. The earlier Cargo invocation for release workflow
  verification runs outside that wrapper. [Workflow source](https://github.com/Miraius-LLC/azami/blob/16710fc074904dc78c0eca5ce57a4614524c7282/.github/workflows/ci.yml#L35)
- All six sampled runs restored a fallback compiler archive of about
  1.05–1.06 GB. They hit 89.7–92.4% of requests counted as hits or misses.
  For example, the latest reported 970 hits and 111 misses from 1,517
  compile requests, plus 414 non-cacheable calls. The hit rate alone
  gives no wall-time saving. Transfer took 7–16 s to restore and 5–69 s
  to save. The two longest saves were 50 and 69 s even though the
  workspace steps were the two shortest in the sample.
- A scheduled run (49229520166) logged no restored compiler archive,
  55 hits and 939 misses, a 209 s workspace step and a 263 s Rust job.
  The schedule checks out develop using the workflow definition on the
  default branch. This run had fewer tests and different workflow steps.
  It shows that a cold start occurs and can still get hits within the
  run. It cannot quantify the benefit of the current cache.
- The previous Azami shared-key study found zero and 25 s regressions in
  its retained warm pairs and declined a shared-key/restricted-save
  policy. That study used exact hits on a measurement ref and only 60
  workspace cases. It does not tell us the current net effect of
  fallback restore plus per-commit upload. [Previous decision](../experiments/check/shared-rust-cache-policy.md#decision)

### Local check

Existing measurement at `9ff66ef`, recorded in
`docs/experiments/check/workspace-check-stage-profile.md` at `8d5af88`.
The latter commit is a separate research branch at this audit revision.
It used the shared Apple Silicon queue, an empty checkout target and
existing dependency caches, with PostgreSQL outside the sample. The
admitted check took **366.081 s**, after a separate **842.694 s** queue
wait. The earlier request was deferred for the quiet interval. No fresh
local measurement was taken for this audit.

| Stage | Wall (s) |
| --- | ---: |
| Launcher, xtask build and other uninstrumented time | 16.201 |
| xtask workspace policy | 0.055 |
| xtask command surface | 86.594, including 83.621 for the CLI build |
| xtask figures | 0.013 |
| OpenSpec | 0.611 |
| Formatting | 0.682 |
| Clippy | 58.343 |
| Nextest | 200.468, including about 110 for test build and 84.391 for suite execution |
| Doc tests | 3.115 |

Local nextest passed 835 and skipped 38. Even the Actions run at the same
source SHA (`49288316194`) used a different platform, cache policy and
test inventory. The times cannot isolate a platform or compiler-cache
effect. The separate slow-test research covers individual tests, nested
builds, test-local scratch and warm checkout targets.

## Findings and proposed disposition

Severity reflects contributor delay or coverage risk. Effort is an
estimate for investigating and, where supported, making and verifying a
change. The dispositions are recommendations for the review.

| Rank | Observation and interpretation | Impact and confidence | Effort and overlap | Disposition |
| --- | --- | --- | --- | --- |
| 1 | **Compiler cache upload can dominate the job tail.** Two observed saves cost 50 and 69 s. Every sampled run restores a fallback and then saves a new key. Archive transfer tails are established. The effect of saving less often on the next push is unknown. [Save condition](https://github.com/Miraius-LLC/azami/blob/16710fc074904dc78c0eca5ce57a4614524c7282/.github/workflows/ci.yml#L116) | High delay when it happens. High confidence in timings, low in net savings from policy changes. | Small to collect more existing run pairs, medium to test a policy. Overlaps with 2 because it affects CI visibility, and with the earlier cache study on policy. | **Do now:** quantify save tails, restore state, and subsequent run time together. Keep the current policy until a matched sequence shows a net improvement including later misses and runner minutes. |
| 2 | **Builds are the largest local cost and a major CI cost.** The local CLI, Clippy and test builds account for about 252 s. The latest CI also spent ~31 s before finishing command-surface checks and 55 s building nextest. The release guard's Cargo invocation costs 11–17 s and precedes compiler restore. How much the stages recompile versus reuse is unknown. [CLI build entry point](../../xtask/src/command_surface.rs#L403) | High recurring delay. High confidence in local attribution and CI outer bounds, medium for the CI build breakdown. | Small to add or gather stage and freshness evidence in a separate trial, medium to change reuse boundaries. Overlaps with 1 for compiler cache, and with local build research for target reuse. | **Do now:** pursue a matched stage baseline with direct build, link and freshness evidence. Treat release verification and command-surface verification as distinct coverage. Consider timing or reuse changes only after attribution. |
| 3 | **Record-only batches can still pay for the full Rust job.** Runs 49317181846 and 49288316194 cover documentation, research records and research harness files, with no product Rust change relative to each merge's first parent. Both took about 260 s in Rust. CI always calls Rust, while the clean-checkout local entry has a record-only policy. The command-surface scanner still examines active Markdown, and research scripts can have their own checks. [CI call](https://github.com/Miraius-LLC/azami/blob/16710fc074904dc78c0eca5ce57a4614524c7282/.github/workflows/ci-develop.yml#L48) · [Local check](../../.config/mise.toml#L23) · [Scanner coverage](../../xtask/src/command_surface.rs#L90) | High delay for eligible batches. High confidence that the full job runs, medium that a safe subset is common. | Medium to audit change scope and prove coverage and required-check behavior. Overlaps with 4 because a scope decision can affect check topology. | **Defer:** revisit after classifying recent batches against the existing allowlist and identifying exactly which documentation and research gates would still run. |
| 4 | **The docs job is already off the sampled critical path.** The remaining Rust job shares its checkout and Cargo target across stages. Further splitting could shorten critical-path wall time but repeat setup, build and cache transfers. The PostgreSQL adapter block was 16.93 s in one run. Other repositories' shard experiment did not establish a matched wall-time gain. [Job topology](https://github.com/Miraius-LLC/azami/blob/16710fc074904dc78c0eca5ce57a4614524c7282/.github/workflows/ci-develop.yml#L17) · [Cross-repository comparison](rust-ci-and-test-speed-in-other-repositories.md#L34) | Medium possible delay reduction. High confidence in current topology, low in prospective speedup. | Medium to high. Overlaps with 1–3. | **Defer:** revisit if stage timings show a large independent block after charging duplicated setup and build, with complete test inventory and the same merge gate. Keep the release platform job separate. |
| 5 | **Local slow tests have a separate evidence trail.** The longest identity case used 70.734 s of an 84.391 s local suite. The Actions suite varies from 28.64 to 47.24 s across the sampled revisions. The local ranking cannot be transferred directly to Linux. Comparing nested fixture builds is more targeted than adding jobs or changing compiler flags. | Medium local delay. High confidence in the single local observation, low in generalization to CI. | Small to medium for the targeted trial. Overlaps with 2 in total check wall time and directly with the earlier slow-test research. | **Defer to the existing trial:** use its matched repeat before changing those fixtures. Revisit CI-specific tests if a CI timing sample shows a different concentration. |

**Decline** blanket test optimization, cross-worktree sccache sharing,
linker thread limits, and dropping integration or doc tests. The
cross-repository records show unsuccessful or inconclusive timing for the
first three approaches. Dropping coverage would change the workload
instead of speeding up the current check. Azami already adopted reduced
debug information and consolidated storage integration targets. Any
further consolidation needs evidence from specific remaining targets.
Local parallelism and CI coverage were held outside the scope of this
audit. [Cross-repository evidence](rust-ci-and-test-speed-in-other-repositories.md#L17) ·
[Azami experiment decisions](../experiments/improvements/README.md)
