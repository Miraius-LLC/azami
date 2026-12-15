# Reference: Rust CI and test speedups in other repositories

**Date:** 2026-12-14. **Sources:** Coordinators of two other projects using Azami,
summarizing their repositories' experiment and operations records.

These results describe the original revisions, workloads and environments.
No new measurements were made for this reference, and the reported effects
do not establish expected savings in Azami. Source paths below are relative
to the corresponding repository.

## Project A

The configuration was checked against develop revision
`ad2c07d3e46042d927e62b8fb21a0aa52b8b3044`. The observations below come from
the revisions used in each original trial.

| Change | Observed effect and limits | Source |
| --- | --- | --- |
| Restore the GitHub Actions Cargo cache | One miss and one full hit on the same SHA reduced the Linux job from 110 to 78 s and the workspace check from 78 to 49 s. The macOS job went from 44 to 28 s. These numbers are from an older workflow. | `docs/development.md:564–585` |
| Consolidate Domain integration test binaries | Integration targets fell from 25 to 2. Two alternating cold-build pairs went from 14.994 to 12.292 s and from 15.372 to 12.232 s. Apparent output size went from about 593 to 313 MB. Mapped test names and outcomes matched across all 193 tests, including 12 ignored. Test execution itself moved in different directions under different loads. | `docs/experiments/check/domain-test-merge-k585.md:57–103` |
| Reduce dev/test debug info from level 2 to 1 | Source lines in backtraces were retained in the verified conditions. One cold build per version went from 28.480 to 21.267 s, the subsequent test build without running tests from 52.526 to 37.619 s, and apparent target size fell 31.25%. The one-line rebuild used more CPU with the candidate, but load and checkout conditions differed. The macOS source-line check was pending. | `docs/plans/bench-toolbox.md:794–816` |
| Optimize only the NNUE crate in tests | Two runs per version with the fixed workload reduced median CPU time from 13.735 to 9.025 s and instructions by 48.57%, with the same comparisons and sessions. Cold compilation cost an extra 1.43 CPU s in one run per version. The whole workspace check was not measured. | `docs/experiments/check/nnue-test-opt-level-t882.md:7–36` |
| Reuse identical builds inside a test run | The same helper build ran once instead of three times, or zero times with a verified warm stamp. The three affected tests passed. The reported CPU saving is descriptive because load differed. Missing or invalid stamps caused a rebuild. | `docs/experiments/improvements/README.md:226` |
| Disable incremental compilation for a one-off cold check | Allocated space fell 51.35% across two pairs, with the same test names and results. Project A keeps this as an optional space-saving check. There is no established speed saving. | `docs/experiments/bench-infra/improvement-decision-details.md:400` |

A workspace-wide test optimization level of 1 missed the warm-run threshold
and increased cold test-build time by 22.5 s. Sharing sccache storage across
worktrees increased hits without a proven wall-time gain, and some ELF build
IDs and debug information differed. Limiting LLD threads reduced runnable
threads, but load variation prevented a wall-time conclusion. No mold
comparison was recorded. See `docs/experiments/improvements/README.md` at
lines 560, 589 and 824.

The main workflow shards nextest and checks that the combined successful
test IDs match the unsharded list, with no missing, duplicate or extra IDs.
The gain from the current shard split has not been measured under matching
conditions. The develop workflow keeps a separate job and cache policy,
restores caches on PRs without saving them there, and uses explicit groups
for tests that must run alone. A wrapper can return early if a tool is
unavailable, so a passing harness entry does not by itself establish that
the wrapper performed its substantive check. The previous attempt to move
a helper build to the start of CI had an unproven net time benefit. See
`.github/workflows/ci.yml:65–170`, `.github/workflows/ci-develop.yml:68–163`,
and `docs/experiments/check/test-and-ci-speedup.md:132–155,301–346`.

## Project B

| Change | Observed effect and limits | Source |
| --- | --- | --- |
| Reuse a target directory within the release checkout | A standard check took 1,122 s and warm `check:reuse` took 256–297 s. The gate, test counts and ignore reasons matched. Changed crates still rebuild. Sharing build results across CI pushes showed no reuse on fresh checkouts. | `.config/mise.toml:7–44`, `.github/workflows/ci-develop.yml:82–114`, 2026-11-21 experiment record |
| Profile the slowest individual tests | Indexing a test-only history lookup reduced a publishing fixture's median from 73.23 to 0.181 s in a Linux guest. Moving a scratch directory to tmpfs reduced another test's median from 7.145 to 0.019 s. Both continued to reject deliberately broken inputs. The tmpfs result concerns disposable test state. | `docs/experiments/improvements/README.md`, L104 trials |
| Serialize the conflicting macOS cases | A nextest group runs the affected I/O-sensitive boundary tests one at a time. The general nextest slow-timeout is 2 minutes with termination after 3 periods. The source does not give a separate speed estimate for the group. | `.config/nextest.toml:1–12` |
| Restore a shared workspace Cargo cache in CI | The workflow pins the cache action and restores only on PRs. The listed CI nextest step runs library and binary tests. Integration and doc tests are outside that step's coverage. | `.github/workflows/ci-develop.yml:5,100–112` |

The repository uses dev optimization level 1 and dependency optimization
level 3. Increasing the records test optimization level to 2 or 3 did not
pay back compilation cost. Changing its debug info to line tables only
fell inside 70 s of A/A spread. A same-tmpfs fixture move also stayed within
A/A variation. No sccache, mold, LLD or incremental comparison was reported.
See `Cargo.toml:13–19` and `docs/experiments/improvements/README.md`.

I/O contention coincided with timeouts in tests that usually take seconds.
The coordinator identified sync waits in those fixtures. On macOS, the
records test group accounted for 462 s in one breakdown, whereas the other
crates took a few to tens of seconds each. A stronger sync operation on
APFS was a hypothesis. A RAM-disk alternative was under investigation.
A separate flaky child-process test was fixed by checking readiness again
at the deadline before declaring a timeout.

## Conditions to carry into a comparison

- Record cold and warm runs separately. Compare wall time and CPU time
  separately, and distinguish fewer builds from faster tests.
- Match revisions, workload, runner conditions, target/cache state and the
  effective set of tests. Verify test IDs, outcomes and ignore reasons when
  consolidating or sharding. Keep negative-case assertions when improving
  a fixture.
- Record I/O contention and isolated groups. A test deadline and its fixture
  startup or cleanup budget can cover different work. Stop or mark a trial
  inconclusive when its starting conditions diverge from the comparison.
- Both reports describe a shared check queue whose already-waiting jobs
  retained the earlier concurrency limit. After requeueing, four jobs ran
  concurrently in the reported case. No throughput or per-job speed gain
  was measured from that change.
