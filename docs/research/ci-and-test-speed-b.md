# CI and workspace check latency audit

**Date:** 2026-12-15. **Researcher:** member-8. **Source revision:**
`16710fc`, matching the local `origin/develop` and the most recent completed
develop push visible at collection time. This is a read-only audit of existing
runs and records. Individual slow tests and their improvement experiments are
covered by a separate investigation.

## Observations

### GitHub Actions

Retrieved job and step timestamps with `gh run view RUN_ID --json jobs`,
and build markers, test counts and compiler-cache counters with
`gh run view RUN_ID --job JOB_ID --log`. Times in seconds. Job wall is
completion minus start, including setup and cleanup. Workspace is the
workflow's reported active time. It excludes runner admission, package and
cache setup, and post-job work. Step timestamps have one-second resolution.

| Develop push run | Checkout | Docs and secrets | Rust job | Workspace | Compiler restore / save | Compiler hits / misses | Non-PG nextest execution | PG adapter stage |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 49333966758 | `16710fc` | 15 | 259 | 193 | 9 / 6 | 970 / 111 | 47.241 | 16.925 |
| 49324493823 | `c402ac54` | 16 | 309 | 226 | 11 / 6 | 983 / 97 | 41.467 | 18.209 |
| 49317181846 | `6f1ec9f5` | 14 | 259 | 185 | 14 / 6 | 998 / 82 | 35.540 | 17.770 |
| 49281619079 | `5d9f806` | 15 | 193 | 138 | 8 / 4 | 996 / 84 | 31.477 | 15.060 |

All four were successful and restored a fallback compiler archive. The
non-PG suite had 807–830 passing tests and 35 skipped depending on revision.
The later PG run had 27 passes in each case. The adapter figure includes PG
inventory checks and execution. It does not include the separate PG
preflight build/test at the start of the workspace command. In the same
order, time from workflow creation to Rust job start was 3, 3, 3 and 4 s.
Creation to workflow update was 262, 315, 262 and 198 s. Exclusion example:
run 49255860995 stopped in nextest after a failure, so its 114 s workspace
time cannot be compared with successful full checks.

| Observed stage in the four pushes | Time | Boundary and evidence |
| --- | ---: | --- |
| PostgreSQL service setup | 9–11 s | GitHub Initialize containers, outside workspace time. Fixture database preparation adds 0–1 s. |
| Tool setup and Cargo dependency restore | 3–5 s for mise, 10–13 s for Rust cache | GitHub step wall. Tool and Cargo archives are separate from compiler objects. |
| Release workflow validation | 11–17 s, plus 1 s to install the release tool | GitHub step wall. This invokes Cargo before compiler-cache restore. |
| Compiler archive transfer | 8–14 s restore, 4–6 s save | GitHub step wall. The restored archives are about 1.05–1.06 GB as reported in the logs. |
| PostgreSQL preflight compilation | 9.17–21.74 s | First `Finished test profile` marker. The actual selected test took 0.005–0.006 s. |
| Workspace policy, rendered help and OpenSpec interval | about 20–38 s | From preflight run-start marker to OpenSpec totals, using whole seconds. This includes workspace gate, help build/check, figures and OpenSpec. The help subprocess captures Cargo output, so this interval does not isolate help compilation. |
| Clippy build marker | 20.90–32.42 s | Cargo `Finished dev profile` after OpenSpec. Rustfmt and command startup are outside that Cargo marker. |
| Normal nextest build marker | 37.36–69 s | Cargo `Finished test profile` before the main nextest run. The nextest execution values are in the first table; they are separate from compilation. |
| PG adapter after normal nextest | 15.060–18.209 s | The two inventories are followed by the run. Test execution was 13.360–15.978 s, with three Cargo completion markers of 0.13–0.22 s per run. |
| Doctest build marker | 0.11–0.21 s | Cargo marker after PG. This is not the total doctest stage wall time. |

These are ranges across different commits, not additive timings or paired
measurements. The reported workspace time includes the intermediate phases
and other command overhead. The sampled develop workflow uses a
short documentation job in parallel with a reusable Rust job. Its concurrency
rule supersedes updates to the same PR only; each push keeps its own run
(`.github/workflows/ci-develop.yml:3–21,48–49`). The Rust job owns the Ubuntu
PostgreSQL service and the serial workspace checks
(`.github/workflows/ci.yml:14–31,64–115`).
Release platform checks are a separate workflow
(`.github/workflows/platform-check.yml:3–11,16–36`).

### Cache effectiveness and comparison limits

- At this revision Cargo dependency caching excludes target artifacts.
  Compiler objects use a 1 GiB sccache limit and a key that includes OS,
  architecture, sccache version, toolchain and checked-out commit, with
  fallback excluding the commit. Workspace checks use the wrapper with
  incremental compilation disabled. Fallbacks can be saved to the exact
  current key (`.github/workflows/ci.yml:32–43,51–63,87–121`).
- Hit shares over hits plus misses in the four pushes were 89.7–92.4%.
  The CI-reported requests also include other outcomes, so the denominator
  is stated here. A restored archive and a high hit count establish reuse,
  not how many seconds it saved. Cache counts also omit compilation done
  by the earlier release workflow verification step.
- Run 48957658182 was a cold main push at actual checkout `40a25fab`.
  It recorded 236 s job, 186 s workspace and 2 hits / 862 misses.
  Scheduled run 49077594440 restored a fallback archive and recorded
  161 s job, 110 s workspace and 817 hits / 47 misses. Both ran 564
  non-PG and 23 PG tests. They are not a same-revision pair:
  scheduled metadata also says `40a25fab`, but checkout logged
  `febc958`. Scheduled run 49229520166 logged actual checkout
  `6beb0aa` with the same metadata SHA and recorded a cold 263 s
  job / 209 s workspace, with 722 non-PG tests and 25 PG tests.
  The workflow's schedule explicitly checks out develop
  (`.github/workflows/ci.yml:35–38`).
- The existing controlled cache trial remains the better comparison
  baseline. Exact-key warm A/A variation was up to 15 s. The shared-key
  and restricted-save candidate was 25 s slower in one warm pair and
  tied in the other. The record declined it. One intended warm sample
  with a missing sccache archive was excluded from paired inference and
  retained in the record ([cache experiment](../experiments/check/shared-rust-cache-policy.md#decision)).

### Local workspace checks

At the audit checkout, `mise run check` can skip a records-only change;
otherwise it calls `cargo xtask check`. The shared entry uses the admission
queue when available. The local default omits PostgreSQL. The rendered help
gate now builds the checkout binary, and the xtask gates are sequential
(`.config/mise.toml:23–39`, `xtask/src/main.rs:89–106,200–215`,
`xtask/src/command_surface.rs:403–428`).

Existing queued, older local phase measurements are below. They use the real
workspace-check path with 46 tests and no PG, so they do not estimate the
current checkout's local duration. The OpenSpec bracket also includes policy
evaluation. Nextest execution is a subset of the nextest command column.

| Local sample | Queue | Active | Cargo metadata | OpenSpec bracket | rustfmt | Clippy | Nextest | Tests inside nextest | Doc-test command |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Cold A | 1149 | 182 | 0.055 | 1.281 | 0.264 | 57.643 | 112.100 | 0.627 | 3.841 |
| Warm A1 | 973 | 8 | 0.035 | 0.749 | 0.177 | 2.460 | 2.729 | 0.730 | 1.827 |
| Warm A2 | 380 | 32 | 0.032 | 0.574 | 0.765 | 5.191 | 16.061 | 2.195 | 8.270 |
| Cold B | 154 | 197 | 0.034 | 0.699 | 1.484 | 72.614 | 107.180 | 0.649 | 5.993 |

Source: [workspace-check phase record](../experiments/check/workspace-check-latency-v0-0-1.md).
A separate older macOS record has three cold / warm full-check samples each,
at medians 31.97 / 4.26 s, with 358 tests passed and five skipped. Its Linux
comparison differs in load and test inventory, and it does not give current
per-phase times. See [macOS record](../experiments/check/apple-silicon-macos-workspace-check.md#timing-results).
No local current-revision phase data was collected in this audit. A new timed
check would be a separate experiment, recorded under `docs/experiments/` and
run through the shared queue without changing its capacity.

## Findings and implications

| Priority and finding | Observed impact and confidence | Estimated effort and overlap |
| --- | --- | --- |
| 1. Build work inside the Rust job is the largest measured boundary | High impact and high confidence in the phase timings. Normal nextest compilation alone was 37–69 s even after cache restore; Clippy was 21–32 s. Which artifacts or units consume the marginal time is still unknown. | Low effort to separate command boundaries and use existing compiler diagnostics; changes to the build are unestimated. Complements the slow-test audit, which concerns execution after compilation. |
| 2. Cache restoration protects compilation, but archive state and actual revision matter | High operational relevance. Four fallbacks yielded high object reuse, but a warm/cold saving at this checkout is unmeasured. Recent archives are near the configured limit. Neither transfer cost nor proximity to the cap establishes eviction as a problem. | Low effort to record state, checkout and stats from existing runs. Controlled policy changes cost multiple runs. Overlaps item 1 at compile time; the prior declined shared-key proposal stays closed. |
| 3. Release workflow verification occupies the Rust job before sccache applies | Medium impact; step wall is confirmed. The full 11–17 s is an upper bound on savings from this boundary, not on reuse itself. Separate setup or duplicate linking could erase savings. | Low effort for attribution, moderate to validate any later change to Rust job boundaries. Overlaps cache and xtask build work; preserve full generated workflow verification. |
| 4. Current parallel split has a clear critical path | Rust job was 193–309 s versus 14–16 s for docs. Splitting off docs again offers no identified gain. Normal test execution and PG are measurable, but another Rust job would repeat some setup and may compile/link again. | Medium to high effort to validate sharding or separate PG with unchanged test inventory, isolated fixtures and completion gates. Overlaps the separate test audit and item 1. |
| 5. Local queue wait and actual check work need separate reporting | Historical queued waits were 154–1,149 s in the phase table, while warm active work was 8–32 s. High confidence in those recorded runs, low confidence they describe today's queue or new help-build phase. Misattribution can send effort toward compiling or test code when admission dominated. | Low effort to reuse the existing queue/active timing protocol. Current local data must wait for an approved sample; no scheduler setting change. Overlaps the historical queue decision and current compile attribution. |

## Proposed disposition for maintainer review

- **Do:** Use comparable existing runs to establish a CI baseline with actual
  checkout SHA, queue/start, per-step wall, build markers, execution counts
  and cache transfer/counters. For any next controlled trial, isolate rendered
  help build and release verifier time before tuning. Keep local queue and
  active times separate. Record matching workloads, A/A spread and coverage
  evidence under the [experiment contract](../experiments/README.md).
- **Not now:** Change archive size or key strategy only when repeated misses
  or evictions and measured net wall time warrant it. Revisit Rust job splits
  or sharding only if matched timing places stable test execution on the
  critical path and the duplicate setup/build cost is accounted for. Keep
  PostgreSQL preflight and inventory safeguards
  (`xtask/src/main.rs:217–237,343–383`). The other repositories' consolidation
  and target reuse results are reference cases with different workloads and
  check surfaces, not expected Azami savings. See
  [cross-repository notes](rust-ci-and-test-speed-in-other-repositories.md).
- **Decline:** Do not reopen the previously declined shared-key and
  restricted-save policy or other repositories' whole-workspace test
  optimization and cross-worktree sccache-sharing proposals on this evidence.
  Do not drop ignored-test checks, doctests, PostgreSQL coverage or workflow
  validation to shorten measured CI time.

Verification in this audit: read-only Git and GitHub Actions inspection and
arithmetic on historical records. No Actions run was triggered, and no local
workspace check, new timing trial, service operation or scheduler change was
performed.
