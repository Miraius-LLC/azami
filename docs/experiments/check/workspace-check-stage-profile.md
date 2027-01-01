+++
[[trials]]
date = "2026-12-14"
topic = "check"
trial_kind = "diagnosis"
title = "Locate slow stages and tests in the workspace check"
status = "On hold"
reason = "Build identity fixtures occupy the first five ranks in one queued baseline. Repeat under matched conditions before selecting changes."
revisit_when = "Repeat the same queued check and compare stage times and slow-test ranks on the same host and cache state."

[[trials]]
date = "2026-12-14"
topic = "check"
trial_kind = "diagnosis"
title = "Defer the stage profile for a quiet interval"
status = "Stopped"
reason = "The reserved quiet interval prevented the first attempt from collecting a baseline."
revisit_when = "Rerun the same stage profile when a complete check can finish outside the quiet interval."
anchor = "quiet-window-deferral"
+++

# Locate slow stages and tests in the workspace check

The temporary stage instrumentation was outside develop.

Separate candidate and A/A spread: Not measured.

## Preregistration

- Question: Which stages account for the wall time of the actual check, and
  which 15 passing tests have the longest individual nextest execution times?
  Inspect source for plausible causes. Test helper complexity, fixed waits,
  synchronous storage and child processes are hypotheses. Keep checks, inputs
  and acceptance rules constant. This baseline does not select an optimization.
- Baseline: `9ff66ef`. No A/B candidate. Temporarily add elapsed-time markers
  to the check branch in `xtask/src/main.rs:90` and the nested help binary
  build in `xtask/src/command_surface.rs:403`. Restore both files afterward.
  Run `mise run check` under the four-slot shared queue. Print nextest passes
  with `NEXTEST_STATUS_LEVEL=pass` and capture combined output. Record queue
  wait separately. Measure xtask launch/build, internal workspace checks,
  command-surface checks, figure checks, OpenSpec, formatting, Clippy, nextest
  and doc tests. Separate nextest execution from its setup/build where the
  summary and build markers allow it.
- Host: shared Apple Silicon development machine, macOS 27.2.1, 18 logical
  CPUs, Rust 1.100.1, default workspace profiles and parallelism. Use this
  checkout's initially empty target with existing dependency caches. Expect
  other admitted work on the host. Record actual load at sample boundaries.
- Sampling: one full baseline after queue admission, without warm-up. Stop
  on failed checks or the reserved quiet interval, keep partial evidence,
  and retry only for the quiet interval outside it. Rank nextest's own
  per-test elapsed seconds rather than adding concurrent tests to wall time.
  A/A spread and A/B effect are unmeasured. Revisit with matched repeated
  baselines before claiming a saving. Keep the full log in restricted local
  evidence storage and publish compact timing data and original checksums.

## Results

### Conditions on 2026-12-14

Ran the check from the checkout root at `9ff66efc33bd0ae848bc7a363479b0de1d25810a`
on the shared Apple Silicon machine, on local APFS. The checkout's target
directory was initially absent. Cargo had its existing dependency caches.
The dev profile used `debug = 1`, and the queue set `CARGO_BUILD_JOBS=8` and
`NEXTEST_TEST_THREADS=8`. Nextest 0.9.152 used the `ci` profile with no
retries. Other workloads were active. The 1-, 5- and 15-minute load averages
were 7.25, 8.01 and 8.33 at the start and 5.30, 7.03 and 7.83 at the end.

The first queue request waited 1,936 s, then returned its slot without
starting the check because admission fell in the 22:30–22:55 JST quiet
interval. The second request entered the queue at 22:55. It waited 842.694 s
and ran 23:09:03–23:15:09 JST. Queue wait is excluded from the check times.

The harness inserted only timing probes in the two preregistered files.
It used monotonic elapsed time and ran the ordinary check commands in their
existing order. Nextest pass logging was enabled to capture each elapsed
time. The tracked source differed from the baseline during the measurement
because of the probes and preregistration.

### Check stages

| Stage | Wall time (s) | Contents |
| --- | ---: | --- |
| Full `mise run check` | **366.081** | Exit 0 |
| Launcher and uninstrumented work | 16.201 | Difference between the full time and the sum of the top-level stages. Includes building and launching xtask. |
| xtask workspace checks | 0.055 | Workspace metadata and policy checks |
| xtask command-surface checks | 86.594 | 83.621 s to build the CLI help binary, then 2.973 s for the remaining checks |
| xtask figure checks | 0.013 | Generated figure verification |
| OpenSpec | 0.611 | OpenSpec validation |
| Formatting | 0.682 | Workspace formatting check |
| Clippy | 58.343 | Cargo reported 58.21 s for its profile |
| Nextest | 200.468 | 84.391 s for the suite. The other 116.077 s include Cargo's test build (reported as 1 min 50 s, rounded) and collection and reporting. |
| Doc tests | 3.115 | Cargo reported 0.29 s for its profile. There were no active doc tests and 24 were ignored. |

Nextest passed 835 cases and skipped 38. The disposable PostgreSQL suite
was outside this run. Build time is included in the rows that invoke
Cargo. The help binary build, Clippy, and the nextest test build together
account for about 252 s (69% of full wall time). The launcher residual
also includes some build time whose duration was not isolated.

### Longest nextest cases

Durations come from nextest. The last column records source inspection
and possible contributors. It does not apportion measured time. See the
[complete timing CSV](workspace-check-test-times.csv) for all 835 cases.

| Rank | Seconds | Case and source | Possible contributor |
| ---: | ---: | --- | --- |
| 1 | 70.734 | [`build_identity::inherited_git_environment_cannot_modify_another_repository`](../../../apps/cli/tests/build_identity.rs#L265) | Runs the ordinary build fixture twice under different inherited Git settings. Each child runs multiple Cargo builds and Git operations against fixture repositories. |
| 2 | 35.448 | [`build_identity::concrete_watches_refresh_identity_and_leave_unchanged_builds_fresh`](../../../apps/cli/tests/build_identity.rs#L67) | Repeated offline Cargo builds across edits, restoration and a linked worktree, with a fresh fixture target. |
| 3 | 30.931 | [`build_identity::removing_linked_git_file_refreshes_identity`](../../../apps/cli/tests/build_identity.rs#L77) | Builds the fixture before and after removal of the linked worktree's Git file. |
| 4 | 20.202 | [`build_identity::shared_target_a_b_a_refreshes_identity`](../../../apps/cli/tests/build_identity.rs#L82) | Git clone plus repeated A/B/A Cargo invocations on one fixture target. |
| 5 | 17.359 | [`build_identity::index_only_change_refreshes_identity`](../../../apps/cli/tests/build_identity.rs#L72) | Several Cargo builds around a Git index update. |
| 6 | 16.893 | [`worker_connection::coordinator_assigns_and_assignee_reads_and_reports_from_verified_panes`](../../../apps/azami/tests/cli_smoke.rs#L3034) | Many CLI children and server, Worker and pane fixture exchanges. The exercised delivery flow also [waits for an input deadline](../../../apps/azami/tests/cli_smoke.rs#L4630). |
| 7 | 16.694 | [`skills::tests::interrupted_staging_is_preserved_and_install_starts_fresh`](../../../apps/cli/src/skills/tests.rs#L211) | Seventeen interrupted install, update or uninstall checkpoint cases. Staged writes [call `sync_all`](../../../apps/cli/src/skills/storage.rs#L454). File operations and synchronous I/O are suspects. |
| 8 | 12.396 | [`release_version_guard::inherited_git_environment_cannot_modify_another_repository`](../../../xtask/tests/release_version_guard.rs#L169) | Runs the pre-push flow twice with decoy repository state, including Git, mise and xtask children. |
| 9 | 10.910 | [`running::foreground_notices_use_both_output_terminals_and_preserve_diagnostics_and_json`](../../../apps/azami/tests/worker_connection/running.rs#L84) | Two locales across six output combinations. Each exercises Worker processes, terminal I/O and connection or exit observations. |
| 10 | 10.296 | [`renewal_expiry_keeps_typed_exit_when_reader_retirement_fails`](../../../apps/azami/tests/cli_smoke.rs#L1037) | Waits for server renewal expiry. The ledger's [renewal interval](../../../packages/storage/src/ledger/event_registry.rs#L263) is 10 s by default. |
| 11 | 7.563 | [`release_candidate::offline_candidate_publication_and_workflow_fixtures`](../../../xtask/tests/release_candidate.rs#L2) | Python fixture runner invokes shell checks, creates test artifacts and verifies publication rules. |
| 12 | 7.391 | [`workers::tests::deferred_candidates_after_a_completed_page_are_not_stranded`](../../../apps/server/src/workers/tests.rs#L3127) | A 39-task in-memory SQLite fixture exercises ledger writes and replay and waits for paged scans. The [scan interval](../../../apps/server/src/workers/registry.rs#L846) is one second. |
| 13 | 5.478 | [`trial::local::tests::cargo_build_does_not_read_checkout_ancestor_configuration`](https://github.com/Miraius-LLC/azami/blob/adccc0f42391ba8fea86c2f09de5964873efaa30/xtask/src/trial/local.rs#L704) | Two Cargo invocations and [two two-second cleanup waits](../../../xtask/src/trial/processes.rs#L332). |
| 14 | 5.399 | [`release_version_guard::publication_guard_rejects_development_and_inconsistent_commits`](../../../xtask/tests/release_version_guard.rs#L190) | Repeated Git fixture operations and guard subprocesses for different identity combinations. |
| 15 | 5.159 | [`workers::tests::deferred_ready_commit_survives_check_expiry_on_the_same_connection`](../../../apps/server/src/workers/tests.rs#L3132) | Seven-task variant with scan waits and a stalled commit. The test advances an injected clock and has a short real blocking probe. |

The five longest cases all exercise build identity. The first case alone
ran for 70.734 s within the 84.391 s suite. Individual cases overlap, so
their durations cannot be added to estimate wall time saved. No helper
complexity, filesystem sync cost or subprocess breakdown was measured.
Wall times are machine-dependent. The influence of host load, cache state
and storage on the case ranking is undetermined.

<a id="quiet-window-deferral"></a>

### Originals and cleanup

Published data: [workspace-check-test-times.csv](workspace-check-test-times.csv),
SHA-256 `561b920ee0d22f19831f5a2de18914d51379ab7d694fabfadfd959578c2d0ac1`.
The public inputs are the baseline source, `Cargo.lock`,
`.config/nextest.toml` and `.config/mise.toml`. To inspect the exact
temporary probe implementation or full output, contact project maintainers
for the restricted local originals under artifact ID `slow-tests-9ff66ef`.

| Original | SHA-256 |
| --- | --- |
| `attempt-1.log` (quiet interval deferral) | `6e3aee5df1cc067786a586d6d6c8c1e9a5d1b235997c2d14ce513629007c00ad` |
| `attempt-2.log` (completed check) | `9d6ec056944dbe3a839d1167916d054ede561584763b73b98f15020a514afc11` |
| `measure.py` | `3832dfadfea4bb86f65680ffaee0c2cbcb70e3a383e90b5533990e48dbad302a` |
| `queue.py` | `32b9e8408ef5ba687ebbca31e085720d416839f137206921f85a6781bb3af0ce` |
| `summarize.py` | `11368e13c172f05910af8a94ba3384487f370a5ed6868124f97b81758a162e9f` |
| `target/debug/xtask` | `914264fa2729315dcd64d8976249a75165f243e62789d505d6190746bf17e905` |
| `target/debug/azami` at check completion | `51fc04b6fa75409158c6126bf9108b3ba0032b09e110e98ff209281b01d05124` |

Both queue invocations exited and returned their slots. The two source
files were restored byte for byte. Cargo's normal target outputs and the
restricted evidence were retained.

## Decision

**On hold.** One baseline established where the time went. There was one
completed sample, zero A/A pairs and zero A/B pairs. A/A spread and A/B
effect are **not measured**. No optimization was selected.

## Revisit conditions

Repeat the same queued check at the recorded revision with matching cache
state, concurrency, input and logging. Reopen the build identity diagnosis
if its repeated fixture builds still dominate the longest cases. Measure the
two child runs and their nested Cargo stages separately while keeping both
Git isolation assertions. If synchronous I/O remains a suspected cause in
the skills case, compare APFS and a RAM-backed fixture location with the
same operations and sync calls. Measure helper invocations and visited
records on bounded input sizes before attributing a cost to complexity.
Evaluate any later candidate against matched A/A spread and verify the same
check exit status and test inventory.
