# Workspace check experiments

Cross-workspace checks, CI, and build and test costs.

[Experiment guide](../README.md) · [Improvements index](../improvements/README.md)

## Records

- [Focused trials for two slow workspace tests](slow-test-fixture-trials.md)
- [Remove duplicate deadline waits from locale checks](worker-deadline-test-wait.md)
- [Workspace check on Apple Silicon macOS](apple-silicon-macos-workspace-check.md)
- [Limited development debug information](limited-development-debug-info.md)
- [GitHub Actions Rust cache policy](shared-rust-cache-policy.md)
- [Storage integration test binaries](storage-integration-test-binaries.md)
- [Workspace check and developer wait before v0.0.1](workspace-check-latency-v0-0-1.md)

## Raw samples

- [storage-integration-test-binaries.csv](storage-integration-test-binaries.csv)

<!-- Generated topic decisions -->

## Adopted

| Date | Category | Title | Decision | Reason | Details |
| --- | --- | --- | --- | --- | --- |
| 2027-01-02 | Wall | Keep xtask's package variables out of its Cargo commands | Adopted | Switching between xtask and plain Cargo no longer rebuilds 21 crates. | [Record](../check/xtask-cargo-environment.md) |
| 2026-12-28 | CI time | Catch Windows Rust regressions during Unix workspace checks | Adopted | Caught the Windows-only type error from macOS and passed the MSVC check from Linux. | [Record](../check/windows-cross-clippy.md) |
| 2026-12-24 | Wall | Replace shell startup in the Windows provider shutdown fixture | Adopted | Approval arrived sooner in all three paired Windows trials and the same disconnect and job reaping checks passed. | [Record](../check/windows-provider-fixture.md) |
| 2026-12-22 | Wall | Compare SQLite Ledger fixture runtime under default parallelism | Adopted | A private-cache WAL fixture preserves the production read and write overlap. Library test timings are descriptive. | [Record](../check/sqlite-runtime-fixtures.md) |
| 2026-12-21 | Size | Release module splits | Adopted | Each measured split had a release file-size change below 1% with the original behavioral tests preserved. | [Record](../check/historical-build-and-release-cost.md#release-module-splits) |
| 2026-12-21 | Wall | Keep shared-entry fixture logs on failure | Adopted | The candidate exposed child logs during panic and kept successful tests quiet. Both focused timing changes were within baseline variation. | [Record](../check/shared-entry-failure-logging.md) |
| 2026-12-20 | Size | Compare line-table debug information in workspace test builds | Adopted | The cold workspace test target used 30.82% fewer allocated bytes and retained a source-located panic backtrace. | [Record](../check/development-line-tables-size.md) |
| 2026-12-19 | Size | Share type-independent Formation RPC work | Adopted | The queued Linux confirmation exceeded the registered .text threshold with a 0.159% reduction in both pairs. The ELF shrank and the client tests passed. | [Record](../check/azami-release-monomorphization.md#follow-up-rpc) |
| 2026-12-15 | Wall | Reuse the nextest CLI for rendered help | Adopted | The workspace check uses its existing nextest run for rendered help and drops the separate Cargo build. The warm standalone comparison did not show a speedup. | [Record](../check/rendered-help-nextest.md) |
| 2026-12-15 | Wall | Compare APFS and RAM-backed scratch for skills recovery | Adopted | RAM-backed scratch shortened the recovery test by 13.147 seconds in paired median with all 17 checkpoints and 255 sync calls preserved. It is opt-in through AZAMI_TEST_SKILLS_SCRATCH; the default check does not use it. | [Record](../check/slow-test-fixture-trials.md#skills-scratch) |
| 2026-12-12 | Wall | Remove duplicate deadline waits from locale checks | Adopted | The selected tests passed at both revisions. Their combined median execution time fell by 3.371 seconds. | [Record](../check/worker-deadline-test-wait.md) |
| 2026-12-07 | Instructions | Limit development debug information | Adopted | Both instruction reductions exceed the 0.1% A/A bound and wall remains within the 17.13% A/A bound. Revisit if limited debug information impedes common debugging tasks. | [Record](../decisions/limit-development-debug-information.md) |
| 2026-12-07 | Instructions | Merge storage integration test binaries | Adopted | The candidate exceeds the 0.5% adoption threshold, preserves the test inventory, and leaves ordinary library build instructions within the predefined tolerance. | [Record](../decisions/merge-storage-integration-test-binaries.md) |

## Declined

| Date | Category | Title | Decision | Reason | Details |
| --- | --- | --- | --- | --- | --- |
| 2026-12-30 | Wall | Run disposable PTY tests in the macOS workspace check | Declined | One of 20 consecutive macOS runs failed when its PTY peer exited. | [Record](../check/macos-disposable-pty-tests.md) |
| 2026-12-18 | Latency | Compare SSD and APFS RAM-backed SQLite test Ledgers | Declined | RAM shortened the four tests by 4.1% in paired median and increased median end-to-end time from 0.485 s to 2.211 s. | [Record](../check/sqlite-test-ramdisk.md#results) |
| 2026-12-18 | Diagnosis | Count SQLite sync work on SSD under production load | Declined | Both SSD passes counted 1,380 fsync calls and zero full or data-only syncs, with aggregate sync shares below 8%. | [Record](../check/sqlite-test-ramdisk.md#ssd-sync-count-follow-up) |
| 2026-12-07 | CI time | Reuse workspace build outputs through Actions cache | Declined | The observed cache path did not avoid recompilation after a fresh checkout. | [Record](../decisions/reuse-workspace-build-outputs-in-actions.md) |
| 2026-12-07 | CI time | Share the Rust cache across CI jobs | Declined | Neither pair cleared the decision threshold. Revisit if default-branch and pull-request restore data show a material gap in cache hits. | [Record](../decisions/share-the-rust-cache-across-ci-jobs.md) |

## On hold

| Date | Category | Title | Decision | Reason | Details |
| --- | --- | --- | --- | --- | --- |
| 2027-01-01 | CI time | Run the PostgreSQL recovery soak beside the other full-check stages | On hold | The overlapped run was 315 seconds shorter but failed one PostgreSQL test on a timing race. | [Record](../check/postgres-soak-overlap.md) |
| 2026-12-28 | Wall | Compare full checks on two Apple Silicon hosts | On hold | The full check took 267 seconds on the 18-core host and 499 seconds on the 10-core host. Parallelism and Windows target coverage differed, so the gap has no single cause. | [Record](../check/apple-silicon-host-comparison.md) |
| 2026-12-25 | Wall | Compare warm E2E job counts on Linux | On hold | The two one-job runs had different failed scenes. The observed wall-time reduction includes scenes which ended early. | [Record](../check/e2e-scene-parallelism.md#linux-warm-sweep) |
| 2026-12-25 | Wall | Compare warm E2E job counts on macOS | On hold | The repeated one-job sample gained one failed scene. Two and four jobs shortened wall time while changing which scenes failed. | [Record](../check/e2e-scene-parallelism.md#macos-warm-sweep) |
| 2026-12-24 | Diagnosis | Count loopback connections in the Message read fixture | On hold | Both serial runs used 39 client and 39 proxy upstream connections. Only three client connections read the Picker view after a Worker notification. | [Record](../check/message-read-fixture-connections.md) |
| 2026-12-21 | Wall | Run the CLI tests without the bundled terminal plugin | On hold | The follow-up added 35.22 s over the faster check. Its 12.11 s baseline spread also exceeded the registered limit. | [Record](../check/herdr-off-test-execution.md) |
| 2026-12-21 | CI time | SQLx facade and migration macros | On hold | The derive-only variant could not expand embedded migrations. The direct macro variant compiled both backends without clearing the timing threshold. | [Record](../check/historical-build-and-release-cost.md#sqlx-facade-and-migration-macros) |
| 2026-12-20 | Diagnosis | Diagnose PostgreSQL commit timeouts in coordinator tests | On hold | The baseline also stalls across databases on ext4. Both revisions waited on WAL under ext4, and none of the ten matched cohorts reproduced the deadline failure. | [Record](../check/postgres-coordinator-commit-timeouts.md) |
| 2026-12-19 | Diagnosis | Survey monomorphization in the Azami release binary | On hold | The release baseline finds repeated JSON writer symbols and plausible RPC duplication, but does not isolate substantial code that a type-independent split would remove. | [Record](../check/azami-release-monomorphization.md#baseline) |
| 2026-12-19 | Diagnosis | Survey retained function copies in release and dist builds | On hold | The Linux profile pair prioritizes Delivery RPC retries for a source trial. The survey verifies symbol counts and sizes only. | [Record](../check/azami-release-monomorphization.md#mono-watch-profiles) |
| 2026-12-15 | CI time | Baseline the existing CI and local workspace check stages | On hold | The baseline distinguishes admission, compilation, test execution and cache transfer. Different commits and conditions prevent a paired estimate of any change. | [Record](../check/ci-stage-baseline-2026-12-15.md#preregistration) |
| 2026-12-15 | Diagnosis | Diagnose the Rust job timeout during Docker cleanup | On hold | The runner trace places the delay in force-removal. A PostgreSQL shutdown change has no measured benefit. | [Record](../check/ci-stage-baseline-2026-12-15.md#rust-job-timeout-follow-up) |
| 2026-12-15 | CI time | Refresh the develop CI stage baseline | On hold | The workspace check took the largest share of wall time in the seven observed successful Rust jobs. Differences in checkouts, tools and caches prevent a causal comparison. | [Record](../check/ci-stage-baseline-refresh.md) |
| 2026-12-15 | Wall | Compare workspace check body time with one and four active checks | On hold | Preregistered at the existing four-slot limit. Body time and queue wait are unmeasured. | [Record](../check/shared-check-concurrency.md) |
| 2026-12-15 | Wall | Narrow the build identity Git isolation fixture | On hold | The focused fixture used 24 fewer nested builds, but its 10.30-second median saving stayed within the 16.277-second A/A bound. | [Record](../check/slow-test-fixture-trials.md#build-identity) |
| 2026-12-15 | Diagnosis | Count disk sync calls in selected SQLite tests | On hold | SQLite used no full sync calls in the sampled paths, and ordinary sync accounted for about 3% and 7% of the two slow smokes. | [Record](../check/sqlite-test-sync-audit.md) |
| 2026-12-14 | Diagnosis | Locate slow stages and tests in the workspace check | On hold | Build identity fixtures occupy the first five ranks in one queued baseline. Repeat under matched conditions before selecting changes. | [Record](../check/workspace-check-stage-profile.md) |
| 2026-12-07 | Wall | Compare the optional compiler cache against the current check path | On hold | Benchmark the optional cache at fixed cache state and passing test identities before changing the default. | [Record](../decisions/compare-the-optional-compiler-cache-against-the-current-check-path.md) |
| 2026-12-07 | Wall | Profile binding regeneration and the release tag guard | On hold | Profile first and preserve byte equality and pre-push assertions. | [Record](../decisions/profile-binding-regeneration-and-the-release-tag-guard.md) |
| 2026-12-07 | Latency | Record admission and active check time separately before tuning scheduling | On hold | Start with low-effort timing instrumentation. Revisit scheduling with queue occupancy, active time, and fixed capacity. | [Record](../decisions/record-admission-and-active-check-time-separately-before-tuning-scheduling.md) |
| Unknown | Wall | Cold and warm workspace checks across macOS and Linux | On hold | The host, load and test selection differed, limiting the comparison to baseline observations. | [Record](../check/apple-silicon-macos-workspace-check.md#timing-results) |

## Stopped

| Date | Category | Title | Decision | Reason | Details |
| --- | --- | --- | --- | --- | --- |
| 2026-12-24 | Wall | Schedule independent E2E scenes concurrently | Stopped | The shared host was released after one cold run whose product revision predates the ordinary-terminal fix. | [Record](../check/e2e-scene-parallelism.md#results) |
| 2026-12-14 | Diagnosis | Defer the stage profile for a quiet interval | Stopped | The reserved quiet interval prevented the first attempt from collecting a baseline. | [Record](../check/workspace-check-stage-profile.md#quiet-window-deferral) |
| Unknown | Wall | Initial Apple Silicon workspace check | Stopped | Nextest stopped after two failures, leaving 252 tests unrun. | [Record](../check/apple-silicon-macos-workspace-check.md#results) |

## Revisit conditions

- **Run the PostgreSQL recovery soak beside the other full-check stages** — Fix the event race in the Team reference test, then repeat the overlapped run against the registered criteria. ([Record](../check/postgres-soak-overlap.md))
- **Run disposable PTY tests in the macOS workspace check** — Run the same ten-test workload and compare against zero failures in 20 runs and at most 15 seconds of added workspace test time. ([Record](../check/macos-disposable-pty-tests.md))
- **Compare full checks on two Apple Silicon hosts** — Run the same revision on both hosts with equal Cargo and Nextest parallelism, the same targets installed, and three samples per host. ([Record](../check/apple-silicon-host-comparison.md))
- **Compare warm E2E job counts on Linux** — Use the same product and harness with a stable one-job failure set. ([Record](../check/e2e-scene-parallelism.md#linux-warm-sweep))
- **Compare warm E2E job counts on macOS** — Repeat the mixed workload with stable scene outcomes before considering a different default. ([Record](../check/e2e-scene-parallelism.md#macos-warm-sweep))
- **Schedule independent E2E scenes concurrently** — Supply the approved current product executable, then establish a fresh warm baseline and repeat the quick stage at jobs 1, 2, 4, 8, and 16. ([Record](../check/e2e-scene-parallelism.md#results))
- **Count loopback connections in the Message read fixture** — If a fixture or product change proposes eliminating connections, repeat the exact serial case with route counts and verify the original authority and replacement assertions. ([Record](../check/message-read-fixture-connections.md))
- **Run the CLI tests without the bundled terminal plugin** — Not recorded ([Record](../check/herdr-off-test-execution.md))
- **SQLx facade and migration macros** — Recheck if the upstream feature gates change. For a generic code trial, isolate one emitted family and compare matched builds. ([Record](../check/historical-build-and-release-cost.md#sqlx-facade-and-migration-macros))
- **Diagnose PostgreSQL commit timeouts in coordinator tests** — Compare matched full PostgreSQL cohorts with transaction and device telemetry during the affected writes. ([Record](../check/postgres-coordinator-commit-timeouts.md))
- **Survey monomorphization in the Azami release binary** — Profile generic copies and IR in azami-client on the same Linux release entry point, then compare one established candidate with matched A/A and A/B samples. ([Record](../check/azami-release-monomorphization.md#baseline))
- **Survey retained function copies in release and dist builds** — Compare a single Delivery RPC split against matched release and dist baselines with the existing client tests. ([Record](../check/azami-release-monomorphization.md#mono-watch-profiles))
- **Compare SSD and APFS RAM-backed SQLite test Ledgers** — Repeat the same test pass if sync becomes a materially larger share or a shared RAM volume can amortize its setup cost within the measured check. ([Record](../check/sqlite-test-ramdisk.md#results))
- **Count SQLite sync work on SSD under production load** — Reopen if the same SSD pass shows expensive syncs or an aggregate sync share of at least 10%. ([Record](../check/sqlite-test-ramdisk.md#ssd-sync-count-follow-up))
- **Baseline the existing CI and local workspace check stages** — Compare a matched candidate only after measuring same-SHA A/A spread for the complete required check. ([Record](../check/ci-stage-baseline-2026-12-15.md#preregistration))
- **Diagnose the Rust job timeout during Docker cleanup** — If force-removal recurs, collect Docker daemon and host I/O evidence before testing a shutdown change. ([Record](../check/ci-stage-baseline-2026-12-15.md#rust-job-timeout-follow-up))
- **Refresh the develop CI stage baseline** — Measure same-SHA A/A with fixed coverage, then require the candidate's median Rust job wall reduction to clear both 10% and the measured A/A spread. ([Record](../check/ci-stage-baseline-refresh.md))
- **Compare workspace check body time with one and four active checks** — After the coordinator grants a quiet slot, run the pinned one-versus-four comparison before deciding whether to trial six slots. ([Record](../check/shared-check-concurrency.md))
- **Narrow the build identity Git isolation fixture** — Repeat paired suite measurements with the same workload and qualifying negative controls. ([Record](../check/slow-test-fixture-trials.md#build-identity))
- **Count disk sync calls in selected SQLite tests** — Reopen if a slow test shows significant sync time attributable to repeated fixture preparation that its contract permits sharing. ([Record](../check/sqlite-test-sync-audit.md))
- **Locate slow stages and tests in the workspace check** — Repeat the same queued check and compare stage times and slow-test ranks on the same host and cache state. ([Record](../check/workspace-check-stage-profile.md))
- **Defer the stage profile for a quiet interval** — Rerun the same stage profile when a complete check can finish outside the quiet interval. ([Record](../check/workspace-check-stage-profile.md#quiet-window-deferral))
- **Compare the optional compiler cache against the current check path** — Compare cold and warm workspace check pairs at fixed cache state and unchanged test identities. ([Record](../decisions/compare-the-optional-compiler-cache-against-the-current-check-path.md))
- **Profile binding regeneration and the release tag guard** — Profile both cases with fixed test inputs, then compare workspace check wall time while preserving generated bytes and the pre-push assertions. ([Record](../decisions/profile-binding-regeneration-and-the-release-tag-guard.md))
- **Record admission and active check time separately before tuning scheduling** — Compare the shared check entry point at fixed scheduler capacity after measuring queue occupancy and active time separately. ([Record](../decisions/record-admission-and-active-check-time-separately-before-tuning-scheduling.md))
- **Reuse workspace build outputs through Actions cache** — Not recorded ([Record](../decisions/reuse-workspace-build-outputs-in-actions.md))
- **Share the Rust cache across CI jobs** — Revisit if default-branch and pull-request restore data show a material gap in cache hits. ([Record](../decisions/share-the-rust-cache-across-ci-jobs.md))
- **Initial Apple Silicon workspace check** — Require both failed CLI tests to pass on macOS before collecting a complete workspace check. The subsequent comparison used the corrected revision. ([Record](../check/apple-silicon-macos-workspace-check.md#results))
- **Cold and warm workspace checks across macOS and Linux** — Repeat matched revisions with the same cache and test selection and collect paired wall timings under controlled load. ([Record](../check/apple-silicon-macos-workspace-check.md#timing-results))
