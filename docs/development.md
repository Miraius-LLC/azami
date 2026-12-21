# Development

## Set up and check a checkout

Install Git, mise, rustup, and a native linker. From the root of a fresh Azami
checkout, run these commands in order:

```sh
mise install
mise exec -- lefthook install
mise run check
```

If mise reports that the project configuration is untrusted, review
`.config/mise.toml` and `.config/mise.lock`. If you trust the configuration,
run `mise trust` from the checkout root and then run the commands above.

mise installs the tools declared by the project, including Bun for OpenSpec.
rustup selects the Rust toolchain specified in `rust-toolchain.toml`. The
second command installs the Git hooks in this checkout. Lefthook reads
`.config/lefthook.yml` and loads hook scripts from `.config/lefthook/`.
The pre-commit hook checks formatting, scans staged changes with Gitleaks,
and rejects lines starting with `<<<<<<<` or `>>>>>>>` in staged files.
After resolving a merge or cherry-pick conflict, stage the resolved files
before continuing.
For pushes that update a branch, the pre-push hook runs
`mise run check:shared` once unless the push qualifies for the record-only skip.
Before invoking checks, pre-push unsets every variable listed by
`git rev-parse --local-env-vars`. Fixture Git and build commands also remove
all inherited `GIT_*` variables and disable system/global Git configuration.
Build identity and release helpers remove inherited `GIT_*` variables so
Git discovers their intended working directory; ordinary on-disk Git
configuration still applies to production commands. Regression tests point
these variables only at disposable decoy repositories and compare all decoy
files, including refs, index, objects, and configuration, before and after.
Pre-commit's staged-file checks deliberately retain Git's index selection;
they do not create repositories or run test fixtures. Formatting does not
execute build scripts or tests.

If Gitleaks flags a confirmed false positive, add a `gitleaks:allow` comment
on the flagged line and stage the updated file before retrying the commit.

For a release tag such as `v0.0.1`, the hook checks the destination tag
against the workspace version in `Cargo.toml` and the workspace entries in
`Cargo.lock` at the commit being pushed. A mismatch stops the push and names
the file to correct. A tag-only push runs the version check without queuing
the full workspace check.

Use `mise run check` to verify a standalone checkout and record the
result in your pull request. It runs `cargo xtask check` when a full
workspace check is needed.
It skips the full check when the checkout is clean and the range from the
locally fetched integration branch changes only regular, non-executable
Markdown records in `docs/reviews/`, `TODO.md`, or `CHANGELOG.md`. The
pre-push hook applies the same rule to a single fast-forward update to the
integration branch. The full check runs when classification fails or is
unavailable. If you changed files outside the skip list and see
`Workspace check skipped for record-only changes`, run
`mise exec -- cargo xtask check` and report both results in the pull request.

For changes that affect the Ledger, test with SQLite and
[PostgreSQL 19](#continuous-integration) and report the results separately
for each backend.

The standalone check needs no shared infrastructure. If your development
machine already provides a shared test runner, choose it with
`mise run check:shared`. This runs tests through `run-heavy-check` if that
helper is installed. Otherwise it runs `cargo xtask check` locally. If the helper
returns an error, the task reports a check failure. The pre-push hook also
uses this task when it runs the full workspace check.

The workspace check validates dependency boundaries, runs OpenSpec at the
version pinned in `.config/openspec-ci.json`, and runs formatting, Clippy,
nextest, and documentation tests.
`cargo xtask check` also works directly when the check tools are on the
command path.

To opt in to compiler caching, run `mise run check:cached`. mise makes sccache
available for this task, and the task calls `mise run check:shared` with the cache
enabled. The standard setup and pre-push hook work without sccache.
See [Releasing](release.md) for the maintainer release workflow.

The regular build includes the bundled Herdr integration. To check the CLI
with no terminal plugin, run
`cargo build --locked -p azami --no-default-features --bin azami`.
CI checks that the standalone product dependency graph excludes the plugin
and runs its Team help entry point.

## Verify on native Windows

Use the pinned MSVC Rust toolchain with rustfmt and Clippy, Visual Studio
Build Tools with the C++ workload and Windows SDK, Git for Windows, mise,
and `jq`. In the check session, put Git for Windows' `usr\bin` on PATH so
the release fixtures can find `sh` and `sha256sum`. From a local checkout
that includes Git history, run:

```powershell
mise install
mise exec -- cargo xtask check
```

The full check includes tests that use Windows Credential Manager.
An SSH session lacks access to the logged-on user's Credential Manager,
so those tests fail when run directly over SSH. Run
`mise exec -- cargo xtask check` in an existing Windows logon session for
the same standard user. To launch the check over SSH, register a temporary
on-demand Task Scheduler task with
`New-ScheduledTaskPrincipal -UserId <account> -LogonType Interactive -RunLevel Limited`.
Set the checkout as the working directory and use a PowerShell action that
sets up PATH as shown above, runs the full check, and records its output
and exit code. Start the task with `Start-ScheduledTask`, collect the output
and exit code, then unregister the task with `Unregister-ScheduledTask`.

The native Windows check covers CLI arguments and diagnostics, loopback
RPCs, SQLite, and shared Worker protocol behavior. It exercises a child
Server reopening a SQLite Ledger at an absolute path with spaces and
non-ASCII characters. It verifies that operations without a supported
protected-state implementation return `local_protected_state_unsupported`
(exit 69) before reading input, writing local state, or connecting.

Run the [PostgreSQL 19 checks](#continuous-integration) on Linux or macOS.
Native seat IPC, PTY, POSIX permissions, and service management keep their
supported-platform fixtures. Release distribution and managed Worker
operation remain supported on Linux and macOS.

## Identify a development build

`cargo build --locked --package azami` embeds the source commit and the
state of its build inputs. `azami --version` reports, for example,
`azami 0.0.3-dev (commit <full-sha>; source dirty)`. Stable releases retain
the plain `azami 0.0.3` output.

`clean` and `dirty` cover `apps`, `packages`, `domain`, `plugins`, `locales`,
`xtask`, `assets/brand`, `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`,
`.cargo`, and `.config/clippy.toml`. Nonignored untracked inputs count as dirty.
Edits to documentation within these paths, such as
`assets/brand/terminal-logo.md`, also count. The source state reflects these
paths at compilation.
Cargo watches existing build inputs, Git index/HEAD/reflog/ref paths, and
linked worktree `.git` files. Git discovery uses `--no-optional-locks`, so
it does not refresh the watched index itself. The build helper also records
its compile-time `CARGO_MANIFEST_DIR`, which invalidates a cached library
build script when switching source checkouts with a shared target. Ordinary
Cargo builds need no wrapper; unchanged inputs remain fresh. Normal Cargo
mtime limits apply; preserving old timestamps or editing concurrently is
not supported.

Git-free builds succeed with `commit unknown; source unknown`. Automation
can supply `AZAMI_BUILD_COMMIT` (a full hexadecimal SHA) and
`AZAMI_BUILD_SOURCE_STATE` (`clean`, `dirty`, or `unknown`) at build time.
These are explicit provenance assertions, not an attestation. A commit-only
override keeps that commit with unknown state; a state-only override yields
unknown for both. Invalid values stop compilation without echoing the value.
Do not use these variables to hide local changes.

### Incremental identity verification

The CLI integration test `build_identity` exercises unchanged builds,
commit-only changes, source and brand asset edits and reversions,
untracked input addition/deletion, documentation-only edits, index-only
removal/restoration, linked `.git` removal, builds without Git metadata, and
switching between checkouts that share a build output directory. The
[build provenance tests](../apps/cli/tests/build_identity.rs) verify that
unchanged inputs and documentation edits outside the watched paths keep
builds fresh, and that removing a watched input refreshes the identity.
Watching concrete paths avoids the unnecessary rebuilds seen when the
build watched a missing file.

## Regenerate figures

Keep a figure's TOML next to its generated light and dark SVGs. Use
[docs/assets/readme](assets/readme/) for README figures, `docs/assets/release/`
for release records, and `docs/assets/experiments/` for experiments.

- `hub` and `worker` are the layouts used by the README.
- `layout` renders an ordered row of regions with labeled boxes.
- `comparison` renders before, after, and A/A width on the same scale.
  The TOML records the unit and a source for each measurement, such as a
  public evidence path and line number or a SHA-256 digest. The SVG retains
  those sources as tooltips. Link the TOML alongside a published chart.

Keep labels short and preview both themes at their display size.

```sh
mise exec -- cargo xtask figures --write
mise exec -- cargo xtask figures
```

Commit the TOML and both generated SVGs together. The second command compares
the tracked files with fresh renders without writing. The workspace check
runs that comparison locally and in CI.

## Check changed dependencies

When adding a dependency, check both its license and advisories against
the repository policy using the tools installed by mise.

```sh
mise exec -- cargo deny --locked --config .config/deny.toml check licenses advisories
```

## Continuous integration

[Develop CI](../.github/workflows/ci-develop.yml) runs on pushes to `develop`
and on pull requests targeting `develop` or `main`. One job checks
documentation and scans Git history for secrets. In parallel, the
[workspace job](../.github/workflows/ci.yml) checks dependency boundaries,
OpenSpec, formatting, Clippy, workflow syntax, unit and integration tests, and
documentation tests. It also supplies a disposable PostgreSQL 19 service to
`cargo xtask check --postgres` through `AZAMI_TEST_POSTGRES_URL`. Set
`AZAMI_TEST_POSTGRES_DISPOSABLE=1` when running PostgreSQL tests against a
disposable database. The test URL must use `postgres://` or `postgresql://`.
Unix sockets and literal loopback addresses can omit TLS. For other
connections, set `sslmode=require`, `verify-ca`, or `verify-full` in the URL.
Name tests that require PostgreSQL with the `postgres_` prefix and mark them
with `#[ignore]` so the local workspace check can run without a database.
After the database target preflight, the PostgreSQL CI step selects those
tests across all workspace test binaries. Before running them, it compares
the selection with Nextest's inventory of ignored tests to catch omissions.
Nextest runs up to four PostgreSQL tests at once so their pools and child
processes share the disposable service's 100 connection slots. Nextest
keeps its default parallelism for the rest of the suite.
Register other ignored tests, such as opt-in benchmarks, by their exact
Nextest binary ID and test name in `NON_POSTGRES_IGNORED` in
[`xtask/src/main.rs`](../xtask/src/main.rs).

CI prepares separate, empty databases for PostgreSQL smoke tests and
experiments. Use the [workspace job's database setup and environment](../.github/workflows/ci.yml)
for the full list of targets. The round-trip trials use separate databases
for empty, many-Team, and active-Team fixtures. The shared-entry lock tests
and the Member and coordinator rebind smoke tests each have their own target.
Use `AZAMI_TEST_POSTGRES_CODE_ENROLLMENT_URL` for the registry reset
fixture, `AZAMI_TEST_POSTGRES_WORKER_HANDSHAKE_URL` for enrolled Worker
handshake, `AZAMI_TEST_POSTGRES_NATIVE_CAPABILITIES_URL` for native
input negotiation and Receipt-only reconnect, and
`AZAMI_TEST_POSTGRES_WORKER_RECOVERY_URL` for saved Worker origin recovery.
Keep these targets separate from report fixtures that use a different
deployment Operator credential.
Set `AZAMI_TEST_POSTGRES_OWNED_COMMIT_URL` and
`AZAMI_TEST_POSTGRES_RECOVERY_CANCEL_URL` to separate, empty databases.
The first fixture controls which Event versions its readers activate.
The second uses the same enrollment credential as the capacity fixture.

Use `AZAMI_TEST_POSTGRES_REPORT_LEDGER_URL` for new report ledger cases
and `AZAMI_TEST_POSTGRES_REPORT_E2E_URL` for report server cases.
`AZAMI_TEST_POSTGRES_MEMBER_REPORT_E2E_URL` supplies the Member report smoke
test in `cli_smoke`. Give that test its own empty database because it compares
the entire Team directory before and after creating a Team.
Use `AZAMI_TEST_POSTGRES_STAGE_B_URL` for the smoke test that adds Roles
from a coordinator seat and retries the same command. Use
`AZAMI_TEST_POSTGRES_MESSAGE_E2E_URL` for Message reads and lookup. Use
`AZAMI_TEST_POSTGRES_SEATED_LIST_URL` for the shared-entry seated lists.
Use separate empty databases in `AZAMI_TEST_POSTGRES_ROLE_CLI_URL` and
`AZAMI_TEST_POSTGRES_ROLE_STORAGE_URL` for Role recipient selection and
its placement-change checks.
Use separate empty databases for the full-Ledger row-count trials through
`AZAMI_TEST_POSTGRES_DISCOVERY_ROWS_URL` and `AZAMI_TEST_POSTGRES_DIRECTORY_TRIAL_URL`.
Use `AZAMI_TEST_POSTGRES_PREPARED_REPLAY_URL` and
`AZAMI_TEST_POSTGRES_NOTICE_REPLAY_URL` for the write and notice replay trials.
Use `AZAMI_TEST_POSTGRES_WINDOW_SEATING_URL` for the window seating fixture.
It uses the same Worker ID as the direct delivery fixture, so give it a separate database.
`AZAMI_TEST_POSTGRES_TASK_COMPLETION_URL` supplies the shared-entry Task
close and cancel process fixture. Use `AZAMI_TEST_POSTGRES_TASK_REPLAY_URL`
for Task and Result replay after restarting matching processes. Set
`AZAMI_TEST_POSTGRES_TASK_WRITE_BOUNDARIES_URL` to a separate, empty
database for the Task write dispatch and reconciliation fixture.
The PostgreSQL preflight requires both Task test URLs and both Worker
capability test URLs above.
Use `AZAMI_TEST_POSTGRES_TEAM_MUTATION_URL`
for shared-entry Team rename and close. Use `AZAMI_TEST_POSTGRES_OPEN_WAIT_URL`
for the Team-wide Task wait fixture. Use `AZAMI_TEST_POSTGRES_ANNOUNCEMENT_URL`
for the announcement request trace and `AZAMI_TEST_POSTGRES_ANNOUNCEMENT_NATIVE_URL`
for cross-Node Message and announcement notice delivery. Use
`AZAMI_TEST_POSTGRES_UNREADABLE_TEAM_URL` for the Worker test that injects
an unreadable Event. Its temporary schema version must stay outside the
Team directory seen by other tests. Use `AZAMI_TEST_POSTGRES_MESSAGE_SWEEP_URL`
for the Message cleanup test. It deliberately locks the Event table and
notice rows to verify that unrelated writes and expiry still make progress.
Apply the production migrations in those cases. The setup
checks database ownership, permission to create objects in the public
schema, and the absence of tables in that schema. The migration tests
continue to use the database at `AZAMI_TEST_POSTGRES_URL` except for the
Formation migration test, which requires a separate empty database at
`AZAMI_TEST_POSTGRES_FORMATION_MIGRATION_URL` for each run.
Pull requests from forks need no repository secrets.

The Worker connection smoke tests in the Linux workspace job put their
SQLite fixtures in `/dev/shm` via `AZAMI_TEST_WORKER_SQLITE_DIR`. They use
WAL and file-backed databases that survive server restarts within a test.
Worker connection and receipt fixtures explicitly apply migrations before
starting the Server with a new SQLite Ledger. The storage tests cover
bounded startup migration. The RAM-backed directory keeps fixture commits
off the disk used for builds. Local runs use the
system temporary directory by default.

To run the skills recovery test on a RAM-backed volume, set the test-only
`AZAMI_TEST_SKILLS_SCRATCH` to an existing writable directory on that volume.
The default check does not set it and uses the normal temporary directory. See
the [slow test fixture trials](experiments/check/slow-test-fixture-trials.md#skills-scratch).

For live Formation workflows, use the
[acceptance protocol](experiments/formation/single-host-acceptance.md).
For release criteria and recorded results on SQLite and PostgreSQL 19,
see the [v0.0.2 release record](release/v0-0-2.md#second-machine-acceptance-status).

Pushes to `main` run the workspace job directly. At 16:40 UTC each day, the
default branch schedules the same job against `develop`, using that branch's
pinned Rust toolchain and dependency lockfile. This scheduled run also checks
for dependency advisories with cargo-deny.

The [platform check](../.github/workflows/platform-check.yml) is a separate
pre-release check.

The [Renovate configuration](../.github/renovate.json) targets `develop`
and allows automatic merging of eligible patch and minor updates after
CI passes. Major updates and Rust toolchain updates require manual approval
and merging.

Run `cargo update` from the workspace root so Cargo reads `.cargo/config.toml`.
Cargo looks for configuration from the current directory and its parents,
even when `--manifest-path` points to a manifest elsewhere.

Cargo waits three days before resolving newly published registry versions.
Versions already in `Cargo.lock` stay eligible, and `cargo install` ignores
the wait. For an urgent fix, override the wait for one targeted update. Use
the same override if raising a dependency's minimum version makes Cargo
report that the required release is too new:

```sh
CARGO_RESOLVER_INCOMPATIBLE_PUBLISH_AGE=allow cargo update -p CRATE --precise VERSION
```

For OpenSpec archive preparation, check that the target base
specification exists for each modified or removed requirement. Strict
validation of pending changes and eligibility to archive a dependent
change are separate checks. Archive the accepted change establishing
the base before the changes that modify it. See the
[Team lifecycle example](../openspec/changes/establish-formation-run-lifecycle/tasks.md).

## Rehearse restoring both sides of the Ledger cutover

Set `AZAMI_TEST_PRE_BASELINE_BINARY` to the absolute path of a pinned
Azami executable from before the baseline switch. Run these opt-in tests
from the candidate checkout with `sqlite3` and PostgreSQL 19's
`pg_dump` and `pg_restore` on PATH. For PostgreSQL, set
`AZAMI_TEST_POSTGRES_DISPOSABLE=1` and supply four separate, empty,
disposable databases through `AZAMI_TEST_POSTGRES_CUTOVER_PREVIOUS_URL`,
`AZAMI_TEST_POSTGRES_CUTOVER_PREVIOUS_RESTORE_URL`,
`AZAMI_TEST_POSTGRES_CUTOVER_CURRENT_URL`, and
`AZAMI_TEST_POSTGRES_CUTOVER_CURRENT_RESTORE_URL`.

```sh
cargo test --locked -p azami --test shared_entry_compat cutover_restores_each_ -- --ignored
```

Each build writes to its own Ledger and restarts on a separate restored
copy. The test verifies the Result body, replay of the original Task and
Result Command IDs, and unchanged Event history on the source and copy.

## Record an improvement

1. Search the [improvements index](experiments/improvements/README.md)
   and [historical decision records](experiments/decisions/README.md) for related work.
   Consult the [measurement index](experiments/README.md#index-of-speed-and-cost-measurements)
   for timing and cost measurements grouped by area.
2. Preregister each performance trial in an [area record](experiments/README.md#experiment-record).
   Use the same inputs and entry point for before-and-after comparisons.
3. Record the [outcome and evidence](experiments/README.md#record-improvement-decisions)
   in the trial record, and regenerate the indexes with
   `cargo xtask decisions --write` in the same change.

## Try the current checkout in isolation

On macOS or Linux, with the checkout prerequisites, OpenSSL, and `herdr` on PATH:

```sh
mise exec -- cargo xtask trial
```

Run from the checkout root. The command builds its current source (including
local changes), starts a loopback HTTPS SQLite server, checks readiness, approves
a combined registration through the Server's local endpoint, connects the Worker, creates a pane in a new named Herdr session, and verifies
that the CLI lists that pane on the enrolled Node. It does not launch agents,
install hooks, replace installed binaries, or operate the main Herdr session.

Each invocation retains a private `/var/tmp/azt-*` directory with dedicated HOME,
XDG config/data/state/cache/runtime, temporary files and build output. Runtime
children receive only these paths, a system PATH, shell and locale settings;
existing Azami/Herdr overrides and agent credentials are not inherited. Build
children additionally use the installed Rust toolchain and share only the
Cargo registry cache through a private Cargo home. Cargo runs offline and
locked: populate missing public dependencies with the normal checkout build
first. The build runs with the private work directory as cwd and selects the checkout
with --manifest-path, so neither the checkout nor its ancestors supply Cargo
configuration. Personal Cargo configuration, credential files, wrappers and
remote compiler caches are not shared. This isolates the supported development flow;
it is not a sandbox for untrusted source or build scripts.

The command prints stage exits and a `result.json` path. The result contains
HEAD, the observed dirty state, binary SHA-256, owned process IDs and cleanup
results; it omits raw child output, credentials, codes, and verification phrases. Failed
build output is withheld too: run the ordinary build separately for compiler
diagnostics. Code enrollment uses a private terminal; Worker credentials remain in
the private data directory, never in command arguments. Treat the retained
directory as secret and remove it when no longer needed. Do not publish its
contents wholesale. Files are private to the current user, not protected from
other programs running as that same user.

### Cleanup ownership and failures

Completion, errors, Ctrl-C and SIGTERM stop process groups whose leaders are
still our unreaped direct children. Status checks use `waitid(NOWAIT)`; only
after TERM/KILL and final observation are children reaped. Further Ctrl-C does
not abort cleanup. Process listings never authorize signals. Processes that
escape those groups are not signalled by recorded PID: any still-observed
candidates are reported in `cleanup.unverified_pids` and `remaining_pids`.
This is bounded observation, not proof that arbitrary daemonized descendants
were discovered. The supported Herdr flow relies on its server shutting down
its pane sessions; the explicit integration test checks that behavior.

Stage failures include a short `next_action` in `result.json`, pointing to
readiness/enrollment documentation or installed Herdr help without publishing
raw output. For cleanup failures, keep the directory and inspect current process
parent/group, start time and executable location against the result's stage
names and private paths. A recorded PID alone is not authority: it may have been
reused. Do not paste it into kill. If ownership cannot be established, leave it
alone and report the uncertainty. Inspect Herdr only with this trial's private
HOME/XDG values and named session, never the main session. Do not remove session
files while a corresponding process might still be live. Inspection or signal
failures, or a missing session-removal confirmation, make the trial fail.
If enrollment started, the trial records its Operator origin and asks
`azami operator forget` to confirm the credential is absent after stopping
the trial processes. If either store cannot confirm removal, such as when
the keyring is inaccessible, an otherwise successful trial exits 1.
`result.json` records `operator_cleanup`, `operator_origin`, and the next
cleanup action. SIGKILL and host failure cannot run cleanup.

After successful process cleanup, the helper also removes the private Herdr
session's saved state and verifies its socket is gone. Other retained trial
artifacts remain private. To exercise interruption after all three services
are live, run the explicit integration test (requires Herdr):

```sh
mise exec -- cargo test -p xtask late_stop_services -- --ignored --nocapture
```

This builds the candidate once and starts three independent private trials.
Each child announces readiness only after the enrolled Node's pane is visible
and server, Worker and Herdr are still alive. The controller then sends SIGINT,
SIGTERM, or SIGINT followed by another SIGINT after cleanup announces that it
has begun. No fixed startup sleep selects the interruption point. It checks
exit 130/143/130, received signal counts, empty remaining-process lists, and
removal of the session state and socket. This real-service test is ignored by
the normal workspace check to avoid repeated builds and provider dependencies.

### Check documented commands for removed CLI syntax

`cargo xtask check-command-surface` checks public guides and help for
removed commands and flags. `mise run check` also rejects obsolete examples.
Diagnostics identify the file, line, and removed form, with a total count.
The source scope and historical exclusions live in
[`xtask/src/command_surface.rs`](../xtask/src/command_surface.rs). Update current
instructions or archive historical records instead of adding per-line exceptions.

The same check looks for private values in tracked Markdown, Fluent messages,
and skill YAML, including historical records. Locally it reads the working-tree
text. CI reads the checked-out commit. Diagnostics report the file path, line,
and kind of match, with the matching text from the file omitted. Use
`/home/example/` or `$HOME` for paths, `server.example.com` for hosts, and
documentation addresses such as `192.0.2.1` or `2001:db8::1` for IP examples.
For URLs, the host check uses the authority. Queries and fragments are outside
the check, including any nested URLs or home paths. For a local file with a
hostname-shaped name, use a path such as `cat ./settings.local`.

The [rendered help test](../apps/azami/tests/rendered_help.rs) shares the
matching policy and scans the CLI that nextest builds for integration tests,
with isolated configuration. It runs in the workspace nextest suite.
The standalone command runs both checks. To run just the help test, use
`cargo nextest run --locked -p azami --test rendered_help`.
