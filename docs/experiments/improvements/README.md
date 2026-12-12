# Improvements index

Performance and latency trials grouped by decision. Category is the
workspace [area](../README.md#index-by-area). Follow each record link for
the measurement conditions, results, and evidence.

Run `cargo xtask decisions --write` after updating a trial record.
See [Record improvement decisions](../README.md#record-improvement-decisions)
for the source format.

<!-- Generated decision table -->

## Adopted

| Date | Category | Title | Decision | Reason | Details |
| --- | --- | --- | --- | --- | --- |
| 2026-12-11 | cli | Reduce CLI runtime startup cost | Adopted | Both changes exceeded the preregistered instruction threshold. Keep the default worker count for Server and Worker. Shared-machine elapsed-time variation limits timing claims. | [Record](../decisions/cli-runtime-startup.md) |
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

## On hold

| Date | Category | Title | Decision | Reason | Details |
| --- | --- | --- | --- | --- | --- |
| 2026-12-12 | formation | Defer Codex Delivery stage measurement to v0.0.3 | On hold | Measure session observation, queueing, and Receipt handling separately in the v0.0.3 follow-up before choosing an optimization. | [Record](../decisions/defer-codex-delivery-stage-measurement.md) |
| 2026-12-12 | worker | Measure the installed Codex Receipt hook deadline margin | On hold | Measure startup through exit under a missing or unresponsive Worker before changing the hook deadline or diagnostic lifecycle. | [Record](../decisions/measure-codex-receipt-hook-deadline-margin.md) |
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
- **Change the database or Delivery path for v0.0.2** — Unverified ([Record](../decisions/retain-v002-database-and-delivery-behavior.md))
- **Compare the optional compiler cache against the current check path** — Compare cold and warm workspace check pairs at fixed cache state and unchanged test identities. ([Record](../decisions/compare-the-optional-compiler-cache-against-the-current-check-path.md))
- **Profile binding regeneration and the release tag guard** — Profile both cases with fixed test inputs, then compare workspace check wall time while preserving generated bytes and the pre-push assertions. ([Record](../decisions/profile-binding-regeneration-and-the-release-tag-guard.md))
- **Record admission and active check time separately before tuning scheduling** — Compare the shared check entry point at fixed scheduler capacity after measuring queue occupancy and active time separately. ([Record](../decisions/record-admission-and-active-check-time-separately-before-tuning-scheduling.md))
- **Reuse workspace build outputs through Actions cache** — Unverified ([Record](../decisions/reuse-workspace-build-outputs-in-actions.md))
- **Share the Rust cache across CI jobs** — Unverified ([Record](../decisions/share-the-rust-cache-across-ci-jobs.md))
- **Use SQLite WAL with synchronous=NORMAL** — Compare SQLite WAL synchronous modes after each command uses one transaction. ([Record](../decisions/sqlite-wal-and-normal-synchronous.md))
