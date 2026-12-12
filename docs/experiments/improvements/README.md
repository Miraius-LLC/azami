# Improvements index

Performance and latency trials grouped by decision. Category is the
workspace [area](../README.md#index-by-area). Follow each record link for
the measurement conditions, results, and evidence.

Historical records are still being migrated to these tables. For existing
measurements and their raw data, also consult the
[speed and cost measurements](../README.md#index-of-speed-and-cost-measurements)
and the record lists in the [area indexes](../README.md#index-by-area).

Run `cargo xtask decisions --write` after updating a trial record.
See [Record improvement decisions](../README.md#record-improvement-decisions)
for the source format.

<!-- Generated decision table -->

## Adopted

| Date | Category | Title | Decision | Reason | Details |
| --- | --- | --- | --- | --- | --- |
| 2026-12-12 | check | Remove duplicate deadline waits from locale checks | Adopted | The selected tests passed at both revisions. Their combined median execution time fell by 3.371 seconds. | [Record](../check/worker-deadline-test-wait.md) |
| 2026-12-12 | herdr | Read the macOS Claude process environment with sysinfo | Adopted | Use a maintained safe API for the target PID, with default features disabled and only the macOS system feature enabled. | [Record](../decisions/macos-claude-process-environment.md) |
| 2026-12-12 | storage | Reduce writer occupancy during Member credential revalidation | Adopted | The reduction exceeded the registered 20 ms threshold on both backends. Apply the committed suffix for ordinary Assignment and Report updates. Use full replay for other Events to retain established seating, Run end, and Receipt rules. | [Record](../decisions/member-credential-seat-replay.md) |
| 2026-12-11 | cli | Reduce CLI runtime startup cost | Adopted | Both changes exceeded the preregistered instruction threshold. Keep the default worker count for Server and Worker. Shared-machine elapsed-time variation limits timing claims. | [Record](../decisions/cli-runtime-startup.md) |
| 2026-12-11 | server | Shorten the request drain during server replacement | Adopted | The open API subscription consumed the previous nine-second grace. Two seconds cleared the paired acceptance threshold, and Delivery, Receipt, and Report recovery checks passed on both databases. The experiment records the initial PostgreSQL Report timeout. | [Record](../decisions/server-request-drain.md) |
| 2026-12-08 | cli | Share the parsed CLI message catalog | Adopted | Help and terminal diagnostics can share the parsed product catalog within an invocation. | [Record](../decisions/shared-cli-presentation-catalog.md) |
| 2026-12-07 | storage | Decode fixed SQLite ledger columns by position | Adopted | The improvement exceeded the adoption threshold and preserved normalized output. Most of the remaining read cost is in SQLx fetching, at about 17,000 instructions per event. Stop tuning this path in Azami for now. | [Record](../decisions/decode-sqlite-ledger-columns-by-position.md) |
| 2026-12-07 | check | Limit development debug information | Adopted | Both instruction reductions exceed the 0.1% A/A bound and wall remains within the 17.13% A/A bound. Revisit if limited debug information impedes common debugging tasks. | [Record](../decisions/limit-development-debug-information.md) |
| 2026-12-07 | check | Merge storage integration test binaries | Adopted | The candidate exceeds the 0.5% adoption threshold, preserves the test inventory, and leaves ordinary library build instructions within the predefined tolerance. | [Record](../decisions/merge-storage-integration-test-binaries.md) |

## Declined

| Date | Category | Title | Decision | Reason | Details |
| --- | --- | --- | --- | --- | --- |
| 2026-12-12 | formation | Change the database or Delivery path for v0.0.2 | Declined | The paired results do not establish a user-visible benefit from changing the database or Delivery path for v0.0.2. | [Record](../decisions/retain-v002-database-and-delivery-behavior.md) |
| 2026-12-07 | check | Reuse workspace build outputs through Actions cache | Declined | The observed cache path did not avoid recompilation after a fresh checkout. | [Record](../decisions/reuse-workspace-build-outputs-in-actions.md) |
| 2026-12-07 | check | Share the Rust cache across CI jobs | Declined | Neither pair cleared the decision threshold. Revisit if default-branch and pull-request restore data show a material gap in cache hits. | [Record](../decisions/share-the-rust-cache-across-ci-jobs.md) |
| 2026-12-07 | storage | Enable SQLite WAL with full synchronization | Declined | Keep the current journal settings for v0.0.1. The 100-event result falls short of the adoption criterion. Revisit under quieter matched conditions with a fresh A/A baseline, full synchronization, and recovery verification. | [Record](../decisions/sqlite-wal-full.md) |

## On hold

| Date | Category | Title | Decision | Reason | Details |
| --- | --- | --- | --- | --- | --- |
| 2026-12-12 | formation | Defer Codex Delivery stage measurement to v0.0.3 | On hold | Measure session observation, queueing, and Receipt handling separately in the v0.0.3 follow-up before choosing an optimization. | [Record](../decisions/defer-codex-delivery-stage-measurement.md) |
| 2026-12-12 | worker | Measure the installed Codex Receipt hook deadline margin | On hold | Measure startup through exit under a missing or unresponsive Worker before changing the hook deadline or diagnostic lifecycle. | [Record](../decisions/measure-codex-receipt-hook-deadline-margin.md) |
| 2026-12-12 | cli | Split the Member Report CLI fixture | On hold | Extract the common fixture before splitting assertions by contract. Measure the existing deadline and replacement phases before proposing a speed change. | [Record](../decisions/split-member-report-cli-fixture.md) |
| 2026-12-12 | worker | Use the connected Worker deadline for Delivery recovery | On hold | A Worker override can diverge from the recovery estimate. Define how to share the effective budget and bound the wait before changing behavior. | [Record](../decisions/use-worker-deadline-for-delivery-recovery.md) |
| 2026-12-11 | storage | Index the report-body retention query | On hold | The batch already bounds deletions. Before adding a migration and write amplification, measure the query against the current two-second budget and include the cost to ledger writes. Revisit if scans approach the budget or expired content regularly remains after cleanup. | [Record](../decisions/index-report-body-retention.md) |
| 2026-12-07 | check | Compare the optional compiler cache against the current check path | On hold | Benchmark the optional cache at fixed cache state and passing test identities before changing the default. | [Record](../decisions/compare-the-optional-compiler-cache-against-the-current-check-path.md) |
| 2026-12-07 | check | Profile binding regeneration and the release tag guard | On hold | Profile first and preserve byte equality and pre-push assertions. | [Record](../decisions/profile-binding-regeneration-and-the-release-tag-guard.md) |
| 2026-12-07 | check | Record admission and active check time separately before tuning scheduling | On hold | Start with low-effort timing instrumentation. Revisit scheduling with queue occupancy, active time, and fixed capacity. | [Record](../decisions/record-admission-and-active-check-time-separately-before-tuning-scheduling.md) |
| 2026-12-07 | storage | Use SQLite WAL with synchronous=NORMAL | On hold | Revisit after measuring again with one transaction per command. | [Record](../decisions/sqlite-wal-and-normal-synchronous.md) |

## In progress

No recorded trials.

## Stopped

No recorded trials.

## Unmeasurable

No recorded trials.

## Unverified

No recorded trials.

## Revisit conditions

- **Defer Codex Delivery stage measurement to v0.0.3** — Measure session observation, queueing, and Receipt handling independently on a pinned cross-machine Delivery fixture. ([Record](../decisions/defer-codex-delivery-stage-measurement.md))
- **Measure the installed Codex Receipt hook deadline margin** — Measure startup through exit for the installed hook with a missing or unresponsive Worker before changing the deadline. ([Record](../decisions/measure-codex-receipt-hook-deadline-margin.md))
- **Change the database or Delivery path for v0.0.2** — Not recorded ([Record](../decisions/retain-v002-database-and-delivery-behavior.md))
- **Split the Member Report CLI fixture** — Measure the baseline Member Report CLI fixture on both databases with the same inputs, and separate the deadline and replacement phases before proposing a speed threshold or a fixture split. ([Record](../decisions/split-member-report-cli-fixture.md))
- **Use the connected Worker deadline for Delivery recovery** — Exercise a nondefault Worker deadline on both supported databases. Measure the wait before advancing past a stalled offer, including reconnects and input already in progress. ([Record](../decisions/use-worker-deadline-for-delivery-recovery.md))
- **Index the report-body retention query** — Compare the current join and a retention index on SQLite and PostgreSQL with large live sets and expired backlogs. Revisit if scans approach two seconds or expired content regularly remains after cleanup. Measure the effect on Ledger writes. ([Record](../decisions/index-report-body-retention.md))
- **Compare the optional compiler cache against the current check path** — Compare cold and warm workspace check pairs at fixed cache state and unchanged test identities. ([Record](../decisions/compare-the-optional-compiler-cache-against-the-current-check-path.md))
- **Profile binding regeneration and the release tag guard** — Profile both cases with fixed test inputs, then compare workspace check wall time while preserving generated bytes and the pre-push assertions. ([Record](../decisions/profile-binding-regeneration-and-the-release-tag-guard.md))
- **Record admission and active check time separately before tuning scheduling** — Compare the shared check entry point at fixed scheduler capacity after measuring queue occupancy and active time separately. ([Record](../decisions/record-admission-and-active-check-time-separately-before-tuning-scheduling.md))
- **Reuse workspace build outputs through Actions cache** — Not recorded ([Record](../decisions/reuse-workspace-build-outputs-in-actions.md))
- **Share the Rust cache across CI jobs** — Revisit if default-branch and pull-request restore data show a material gap in cache hits. ([Record](../decisions/share-the-rust-cache-across-ci-jobs.md))
- **Use SQLite WAL with synchronous=NORMAL** — Compare SQLite WAL synchronous modes after each command uses one transaction. ([Record](../decisions/sqlite-wal-and-normal-synchronous.md))
- **Enable SQLite WAL with full synchronization** — Repeat the same SQLite command workload under quieter matched conditions with a fresh A/A baseline and full synchronization. Recheck recovery and use the registered adoption threshold. ([Record](../decisions/sqlite-wal-full.md))
