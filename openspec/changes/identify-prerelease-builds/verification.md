# Build identity review corrections

The baseline is the uncommitted Stage 1 handoff on `48ccc5b`; the candidate
is the same worktree with these corrections. Verification ran on macOS
with Rust/Cargo 1.100.1 and cargo-dist 0.33.0. These are correctness checks,
not performance trials. No publication or production service action ran.

## Publication guard

The original guarded workflow caused actual `dist plan --output-format=json`
to exit 255 with an out-of-date generated workflow diagnostic. A temporary
stable `0.0.3` manifest/lock pair reproduced the same failure with
`dist plan --tag v0.0.3 --output-format=json`. Restoring the new
`allow-dirty = ["ci"]` setting made that stable plan exit 0. Actual
`dist build --tag v0.0.3 --artifacts=global --output-format=json` also exited
0. Global artifact building exercises internal generation checks but does
not build either platform executable; local release archives were not built.
The development manifest and lockfile were restored after the rehearsal.

`cargo xtask release-workflow` replaces the Python generator. With the
pinned dist executable on PATH, it regenerated matching guarded YAML and
exited 0. Removing the guard caused this command to exit 1 and the workspace
regression `release_creation_is_gated_before_dist_host` to exit 101.
Restoring the guard made both pass. The generator restores the original
manifest and workflow before returning a generation/template error.

`cargo test --locked -p xtask --test release_version_guard` passed all six
tests, including stable acceptance, dev/RC rejection, tag/manifest mismatch,
missing/mismatched/malformed lock entries, missing manifest, and existing
Homebrew behavior. The strict validator runs before `dist host --steps=create`
in the plan job; publishing depends on plan success. Neither host creation
nor `gh release create` was executed. An initial new test used
`Value::from_str` for a TOML document and failed; changing it to
`toml::from_str` fixed the test.

## Shared target

A binary-only build-script fixture passed A/B/A even before the fix and
missed the library caching problem. The corrected fixture uses a binary
that depends on a library with the build script, matching Azami. It builds
two checkouts with distinct commits into one target in A/B/A order.
Before the fix, the B assertion failed with `checkout B must not reuse A
identity` (test exit 101). Adding a compile-time `CARGO_MANIFEST_DIR`
dependency to the helper makes the test pass and the subsequent unchanged
A build reports `fresh: true`.

## Independent Git transitions

Before the watch fixes, `index_only_change_refreshes_identity` failed after
`git update-index --force-remove apps/main.rs` without modifying the file.
`removing_linked_git_file_refreshes_identity` independently failed after
removing only the linked worktree's `.git` file. Both test runs exited 101.

After watching the resolved index and existing linked `.git` file, both
pass. The index test also restores the entry without a source edit and
checks clean state. The Git-free test checks unknown commit/state, followed
by a fresh unchanged build. `git --no-optional-locks` prevents discovery from
refreshing the watched index itself. Repeated builds remain fresh, so the
conditional concern about rebuilding on every invocation did not occur;
no latency or cost comparison was performed.

`cargo test --locked -p azami-cli --test build_identity -- --test-threads=1`
passed all seven tests, including existing commit-only, edit/revert,
untracked-add/delete, documentation-only, explicit metadata and stable
format cases. Temporary fixtures were placed below this worktree's target
directory and removed by the test harness.

## Workspace verification

Strict OpenSpec validation passed all 37 items (exit 0).
The first `mise run check` exited 1: formatting and Clippy passed, then
nextest stopped at 40 passed, one failure, 539 unrun and 29 declared skips.
`member_status_bounds_a_stalled_herdr_observation` could not bind its socket
because the worktree-local TMPDIR path exceeded macOS SUN_LEN. The second
attempt used a shorter worktree-local `target/t` but also exited
1: 66 passed, one other socket-path failure, 513 unrun and 29 skips.
The final invocation removed the custom TMPDIR and used the documented
`mise run check` from this worktree with normal disposable system test
fixtures. It exited 0: all 580 nextest tests passed, 29 declared tests were
skipped, and doctests passed. Formatting, Clippy, workspace boundaries,
figures and strict OpenSpec validation also passed.

The final development-version `dist plan --output-format=json` exited 0,
confirming PR planning remains available. `cargo deny --locked --config
.config/deny.toml check licenses advisories` exited 0. `git diff --check`
passed. Only the release workflow's pre-plan guard differs from the pinned
upstream generated YAML. No protocol or Ledger file changed.

Linux, PostgreSQL, local release archive builds and publication were not run.

## Publication gate follow-up

The second review found that the first overlay's full comparison was not
invoked by either release or normal CI, and that generation temporarily
rewrote checkout files. Those first-round claims above are superseded here.

The overlay now includes both the pre-install stable-version guard and an
unconditional `cargo run --quiet --locked --package xtask -- release-workflow`
step after dist installation and before `dist host --steps=create`. Normal
CI installs dist 0.33.0 and invokes the same comparison. Workspace tests
check both steps, their ordering and the normal CI invocation. No new
permission or publishing operation is introduced.

The xtask copies tracked and nonignored regular source files to a temporary
snapshot, removes `allow-dirty` only from the copy and runs generation there.
Check mode never writes either checkout file. Successful `--write` atomically
replaces release.yml while retaining its permissions; Cargo.toml is never
written. Ignored build products and Git metadata are excluded; symlink inputs
are rejected rather than linked back into the checkout. Forced termination
can leave disposable snapshot files, but cannot leave either original
partially generated.

Executed correctness checks on the same macOS toolchain:

- Actual cargo-dist 0.33.0 regeneration with `--write`, followed by the
  check command: exit 0, preserving both overlay steps.
- Replaced one `actions/upload-artifact` SHA in release.yml with a different
  40-character SHA. The exact new workflow check command exited 1, and a
  following publication-sentinel command was not reached. The comparison
  left the modified workflow and original manifest bytes and mtimes unchanged.
  The deliberately changed SHA was restored after the test. No publication ran.
- Started the xtask against a controlled dist fixture that stops itself after
  entering the temporary generation directory, then sent SIGKILL to that
  isolated process group. Both check and `--write` exited by signal 9; original
  Cargo.toml and release.yml bytes and mtimes remained unchanged before and
  after termination. The observed temporary manifest lacked `allow-dirty`,
  confirming interruption occurred inside generation. Test-owned leftover
  snapshots were removed afterward.
- Three generator tests passed, covering full-content drift, check-mode mtime
  preservation, successful write, generator failure and interrupted generation.
  Six release-guard integration tests passed.
- `mise exec -- actionlint -shellcheck= -pyflakes=` exited 0. ShellCheck and
  Pyflakes were explicitly disabled, as in the normal CI lint step.

No GitHub Actions dispatch, Release creation, Linux/PostgreSQL execution or
local release archive build was performed for this follow-up.

The follow-up `mise run check` exited 0: 582 nextest tests passed, 29 declared
tests were skipped, and doctests passed. Formatting, Clippy, boundary checks,
figures and all 37 strict OpenSpec items passed. No new trial of performance
or latency was performed. Final whitespace checking also passed.

## Integration with current develop

The implementation was committed as `4bab7f8`, then merged with
`origin/develop` at `3698932`. Conflicts in xtask command registration,
dependencies and Cargo.lock were resolved by retaining both `trial` and
`release-workflow`; `tempfile` remains an unconditional xtask dependency
because workflow generation also needs it. Development documentation
retains both workflows. The upstream unsafe-code rule and frozen v0.0.2
storage/protocol fixtures were preserved.

The merged `mise run check` exited 0: 593 nextest tests passed, 31 declared
tests were skipped, and doctests passed. All 38 strict OpenSpec items passed.
The actual pinned-dist `cargo xtask release-workflow` check exited 0.
Linux and PostgreSQL checks were not executed here.

The TODO entry remains open: its stated closure requires these behaviors
on `develop`, whereas this operation only merges `develop` into the working
branch. The integration owner can close it when accepting this candidate;
RC remains a separate change and does not block that decision.

The first actual merged `cargo xtask trial` built successfully but exited 1
with `source_changed_during_build`: this review record was edited while its
build was running. This was a verification setup error. The trial's guard
rejected the changed source before starting services, and cleanup reported
no remaining processes. A retry uses the completed merge without concurrent
checkout edits.

The retry of `mise exec -- cargo xtask trial` at merge commit `c4b0f35`
exited 0. Build, source checks, readiness, pairing, Worker enrollment,
isolated Herdr startup, pane creation and Node/pane visibility all exited 0.
Cleanup reported no remaining processes and confirmed removal of the private
Herdr session. Existing services and user configuration were not used or
modified. This demonstrates both merged xtask entry points with real local
execution; no performance conclusion is drawn from the trial.

## Git environment isolation correction

A pre-push invocation exposed a separate correctness bug: inherited Git
repository variables redirected fixture writes outside the temporary
checkout. Reproduction here used only disposable decoy repositories, never
an actual checkout as `GIT_DIR`. Before the fix, the new CLI subprocess
regression exited 101 and changed the decoy branch ref, index, reflogs,
objects, and linked-worktree metadata. The regression compares every decoy
file, including configuration and HEAD, before and after the child exits.

Pre-push now unsets the complete `git rev-parse --local-env-vars` list
before either tag or workspace checks. Fixture Git and Cargo commands use
a shared test helper that removes inherited `GIT_*` variables and disables
system/global Git configuration. The fixture build script independently
rejects leaked Git environment. Production identity and release Git commands
also remove inherited `GIT_*` variables; dist generation and plugin
compatibility subprocesses use the same isolation. The trial adapter already
constructs a clean environment. Pre-commit formatting executes no fixtures;
staged conflict/Gitleaks checks retain their intended hook index context.

Three subprocess regressions cover CLI fixtures and production discovery,
release-workflow fixtures and source snapshots, and release guards plus the
pre-push script. Each runs with both `GIT_DIR`/`GIT_INDEX_FILE` and an expanded
set including worktree/common/object directories, config-count injection,
and config parameters. All destinations are disposable decoys. Existing
fixtures still exercise commits, linked worktrees, and Cargo builds.
The hook test verifies that every local Git variable is absent at the check
boundary, and preserves existing tag acceptance/rejection and branch checks.
No ignored tests were added.

Verification on macOS with Rust/Cargo 1.100.1:

- The initial targeted command selected `azami` instead of `azami-cli` and
  exited 101 without running a test. Early snapshot-helper attempts also
  exited 101: symlinks must be recorded without following them, and decoy
  setup must disable automatic maintenance to avoid concurrent lock-file
  changes. Both issues were corrected before the successful runs.
- The pre-fix CLI regression reproduced writes to the decoy (exit 101).
  After isolation, the targeted CLI and both xtask regressions passed.
- `mise run check` exited 0: 618 tests passed, 32 skipped, with doc tests
  passing. After adding the fixture build-environment assertion, the actual
  pre-push script ran its real `mise run check:shared` path under decoy Git
  variables and exited 0: 618 passed, 32 skipped. All decoy files were
  unchanged. No `git push` was invoked.
- PostgreSQL and other default-ignored tests were not run. Actual dist
  generation/publication and a live trial were not rerun for this correction;
  the workflow snapshot path was exercised with the unit-test generator.
  No running server, Worker, Herdr, or user configuration was changed.
