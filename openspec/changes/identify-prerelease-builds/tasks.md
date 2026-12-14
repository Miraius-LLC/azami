# Tasks

Only Stage 1 is tracked here. Completing these tasks closes this change;
Stage 2 is a separate change and is not an archive prerequisite.

## 1. Stage 1: daily build identity

- [x] 1.1 Set workspace and all workspace lock entries to 0.0.3-dev; verify locked version consistency and document the post-stable next-dev bump without changing historical records.
- [x] 1.2 Add shared build identity and development --version output, preserving exact stable output; verify clean/dirty/unknown, malformed config independence, Git-free builds and the complete/partial override table in design.md, documenting unknown fallbacks.
- [x] 1.3 Add concrete Git/build-input path watching with write-on-change generated metadata; verify linked worktrees, commit-only changes, clean/dirty transitions, untracked files, ignored output and repeated unchanged tuples. Confirm unchanged inputs and documentation-only edits stay fresh; changed build inputs may recompile even with an unchanged tuple. Do not use clean/full rebuild as invalidation.

## 2. Stage 1: running process logs

- [x] 2.1 Log build_identity with role, PID, explicit UTC startup time, version, commit and source state in server/Worker launch paths; verify default visibility and no false startup records for readiness, migration or enrollment commands.
- [x] 2.2 Document saved stderr, service journal and existing container logs, including the build_identity marker and matching process/time; verify a retained record identifies the original process after executable replacement. Missing logs mean unknown; no RPC or Ledger changes.

## 3. Stage 1: mandatory publication guard

- [x] 3.1 Add validation immediately after release workflow checkout and before dist host --steps=create; verify every publishing path depends on success and regenerated workflow retains that ordering. Preserve nonpublishing PR planning and document local pre-push checks as supplemental.
- [x] 3.2 Test negative cases without publishing: matching dev tag/manifests, stable tag with dev workspace, differing stable tag/workspace, differing or missing workspace lock entry, unreadable/malformed version files, and unsupported RC tag. Each must prevent all release creation. Add a matching stable positive case and verify unchanged Homebrew stable comparisons/plugin baseline selection.

## 4. Stage 1: completion

- [ ] 4.1 Run focused identity/log/publication-guard checks and the workspace check on supported platforms; record failures/skips and verify unchanged protocol/Ledger contracts, OpenSpec strict validation and final diff. Stage 1 can close here without RC support.

## 5. Review corrections

- [x] 5.1 Reproduce cargo-dist 0.33.0 internal generation failure; replace the Python overlay with Rust xtask, allow the scoped CI overlay, verify stable plan/build and guard-loss detection without publishing.
- [x] 5.2 Add a library-and-binary shared-target A/B/A regression and refresh the cached helper for each checkout.
- [x] 5.3 Test index-only changes and linked `.git` removal independently; watch those inputs and retain unchanged-build freshness.
- [x] 5.4 Rerun strict OpenSpec validation and `mise run check`; record exits and skipped checks.

## Workflow follow-up

- Propose Stage 2 separately: RC tag acceptance and resolver support, official RC archive metadata, Docker metadata injection, prerelease/not-latest assertions and image approval/channel regression checks. Use the retained workflow survey; do not enable RC publication until those checks pass.
- Publication and binary replacement/rollback remain separately authorized work.

## Initial handoff verification (2026-12-14)

- macOS: focused build identity tests (including linked worktree input changes),
  publication guard/Homebrew tests, startup record unit test, and CLI smoke
  tests were exercised. CLI smoke passed 65 tests with 6 declared skips after
  adapting diagnostic assertions to the new startup record.
- One `mise run check` attempt exited 1: formatting and Clippy passed;
  nextest stopped at 47 passes and one diagnostic-prefix test failure,
  leaving 528 tests unrun and 29 declared skips. The affected CLI suite then
  passed. The full command was not repeated, as requested; task 4.1 remains
  open for complete verification. Linux and PostgreSQL checks were not run.
- Pinned dist 0.33.0 plus the repository overlay regenerated matching YAML.
  Actionlint without ShellCheck passed. Full actionlint reported the same
  five ShellCheck findings in unchanged generated sections as the baseline.
- Actual binaries from an isolated source fixture reported clean and dirty
  with the fixture commit, and unknown commit/state without Git metadata.
  Unchanged builds within that checkout were fresh. A shared-target return
  to another source copy reused old artifacts; that cross-checkout result
  was rejected. The review checkout's binary was restored and its next
  unchanged build was fresh. The initial recommendation was checkout-local
  target directories; the review correction below supersedes that limitation.
- The initial missing-sentinel prototype and an initial fixture quoting error
  were retained in temporary evidence. No production commit, tag, push,
  workflow dispatch, or normal service/configuration change was made.

## Review correction verification (2026-12-14)

See [the correction record](verification.md)
for before/after evidence, intermediate failures and unexecuted checks.

- Identity tests: 7 passed, including failing-before/passing-after library
  shared-target A/B/A, index-only change and linked `.git` removal.
  Unchanged builds remain fresh with index watching; no performance trial ran.
- Release guard tests: 6 passed. Actual cargo-dist 0.33.0 stable plan changed
  from exit 255 to 0; stable global build and nonpublishing dev plan exited 0.
  Guard removal failed both overlay and workspace checks; restored YAML passed.
- Python overlay removed; Rust `cargo xtask release-workflow` regenerates and
  checks the guard while cargo-dist accepts the scoped CI overlay internally.
- Strict OpenSpec validation: 37 passed, exit 0. Dependency licenses and
  advisories: exit 0. Final diff whitespace check passed.
- `mise run check`: final exit 0, 580 nextest tests passed, 29 declared skips,
  doctests passed. Two earlier attempts with a custom worktree-local TMPDIR
  exited 1 because of macOS Unix socket path length; the normal documented
  invocation passed. Both failures are preserved in the correction record.
- Linux, PostgreSQL, local release archive builds and publication were not
  executed. Task 4.1 remains open for the supported-platform completion review.
- No repository commit, push, tag, publication, live service or user
  configuration change was made.

## 6. Publication gate review follow-up

- [x] 6.1 Require the full generated-plus-overlay comparison after dist installation and before Release creation; preserve that check step in regeneration and also invoke it from normal CI.
- [x] 6.2 Generate only inside a temporary source snapshot. Keep check mode read-only and atomically replace release.yml only after successful --write generation. Verify action drift and forced interruption leave the originals intact.
- [x] 6.3 Run focused checks, strict specification validation and the workspace check; record failures and skips.

Follow-up evidence is in the publication gate follow-up section of the
[correction record](verification.md).
Actual action drift stopped the pre-publication check (exit 1); forced
termination during generation preserved original bytes and mtimes in both
modes. The final `mise run check` exited 0, with 582 nextest tests passed,
29 declared skips and successful doctests. GitHub publication, Linux and
PostgreSQL execution were not performed.
