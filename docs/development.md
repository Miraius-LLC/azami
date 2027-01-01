# Development

## Set up and check a checkout

Install Git, mise, rustup, jq, and a native linker. The release fixtures
in the workspace check use jq. Use the
[native Windows setup](#verify-on-native-windows) for the Windows toolchain
and full-check entry point. In a fresh checkout, review
`.config/mise.toml` and `.config/mise.lock` before running project tools.
If you trust the configuration, run this once from the checkout root.

```sh
mise trust
```

[Install the pinned OpenSpec CLI](#install-openspec), then run these commands
from the checkout root.

```sh
mise install
mise exec -- lefthook install
```

mise installs the tools declared by the project. The OpenSpec launcher
checks the version and forwards commands to the external installation.
rustup selects the Rust toolchain specified in `rust-toolchain.toml`. The
`lefthook install` command installs the Git hooks in this checkout. Lefthook
reads `.config/lefthook.yml` and loads hook scripts from `.config/lefthook/`.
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

For a stable or numbered release-candidate tag, the hook checks the destination tag
against the workspace version in `Cargo.toml` and the workspace entries in
`Cargo.lock` at the commit being pushed. It also checks
the tag annotation that approves the Windows candidate. A mismatch stops the
push and names what to correct. A tag-only push runs these checks without
queuing the full workspace check.

On Linux and macOS, use `mise run check` to verify a standalone checkout.
On Windows, use the [native check](#verify-on-native-windows). Record the
result in your pull request. The mise task runs `cargo xtask check` when a full
workspace check is needed.
It skips the full check when the checkout is clean and the range from the
locally fetched integration branch changes only regular, non-executable
Markdown records in `docs/reviews/`, `TODO.md`, or `CHANGELOG.md`. The
pre-push hook applies the same rule to a single fast-forward update to the
integration branch. The full check runs when classification fails or is
unavailable. If you changed files outside the skip list and see
`Workspace check skipped for record-only changes`, run
`mise exec -- cargo xtask check` and report both results in the pull request.

Run the workspace check from a terminal outside Antigravity. Its commands
identify the window they started from, so Azami's seat tests fail when
Antigravity starts them.

For changes that affect the Ledger, test with SQLite and
[PostgreSQL 19](#continuous-integration) and report the results separately
for each backend.

The standalone check needs no shared infrastructure. If your development
machine already provides a shared test runner, choose it with
`mise run check:shared`. This runs tests through `run-heavy-check` if that
helper is installed. Otherwise it runs `cargo xtask check` locally. If the helper
returns an error, the task reports a check failure. The pre-push hook also
uses this task when it runs the full workspace check.

The workspace check validates dependency boundaries, lint inheritance, bundled
skill revisions, command surfaces, and generated figures. It rejects tracked
Python files, runs OpenSpec at the
version pinned in `.config/openspec-version`, and runs formatting, Clippy,
a workspace type check without default features, nextest, and documentation
tests. On Linux and macOS it also runs the standalone Task and Message round
trip once with default features disabled. Windows skips this runtime test
because the fixture uses Unix terminals.
On Linux and macOS, strict Windows Clippy checks Rust without linking native code.
Install its optional target with `rustup target add x86_64-pc-windows-msvc`.
`cargo xtask check` also works directly when the check tools are on the
command path.
For remote runs, redirect stdout and stderr to a regular file on the machine
running the check.

Give each verification run a separate `CARGO_TARGET_DIR` because the standalone build can overwrite `target/debug/azami` while another run uses it.
Put each target directory under your home directory because the enrollment test rejects configuration paths with world-writable ancestors.

To opt in to compiler caching, run `mise run check:cached`. mise makes sccache
available for this task, and the task calls `mise run check:shared` with the cache
enabled. The standard setup and pre-push hook work without sccache.
See [Releasing](release.md) for the maintainer release workflow.

The regular build includes the bundled Herdr integration. To check the CLI
with no terminal plugin, run
`cargo build --locked -p azami --no-default-features --bin azami`.

## Install OpenSpec

Install Node.js 22.20.0 or later with npm and use the OpenSpec version pinned
in `.config/openspec-version`. From the checkout root:

```sh
npm install --global "@fission-ai/openspec@$(cat .config/openspec-version)"
sh .config/openspec-ci --version
```

Keep the installed `openspec` on PATH. On Windows, use PowerShell for
the npm install command and Git for Windows' `sh` for the version check.

## Run the independent end-to-end suite

Before integrating changes to window identity, seats, delivery, Receipts,
or process restarts and replacement, use the
[independent E2E quick stage](independent-e2e.md#run-scenarios).

## Verify on native Windows

Use the pinned MSVC Rust toolchain with rustfmt and Clippy, Visual Studio
Build Tools with the C++ workload and Windows SDK, and Git for Windows.
In the check session, put Git for Windows' `usr\bin` on PATH so
the release fixtures can find `sh` and `sha256sum`. From a local checkout
that includes Git history, complete the [tool setup](#set-up-and-check-a-checkout)
including [OpenSpec](#install-openspec), then run the Windows check from
PowerShell:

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
non-ASCII characters. It verifies that
`node add` without a terminal returns `enrollment_terminal_required` and that
retired credential commands return `invalid_arguments`. Both exit with status 2
before reading input, writing local state, or connecting.

Run the [PostgreSQL 19 checks](#continuous-integration) on Linux or macOS.
Native seat IPC, PTY, POSIX permissions, and service management keep their
supported-platform fixtures. Windows Worker login startup also requires an
interactive sign-out and sign-in acceptance check.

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
Run this check before freezing an integration candidate.

```sh
mise exec -- cargo deny --locked --config .config/deny.toml check licenses advisories
```

## Continuous integration

Run `mise run check` locally for ordinary changes. The maintainer runs
the workspace checks on macOS, Windows, and Linux for integration
candidates. Branch pushes, pull requests, and
the daily schedule do not start project workflows.

For a release, dispatch [platform check](../.github/workflows/platform-check.yml)
once for the exact candidate commit. macOS and Windows each run
`cargo xtask check`. Linux runs
`cargo xtask check --postgres` with a disposable PostgreSQL 19 service. The Linux job also checks documentation,
Git history for secrets, dependency advisories, workflow generation and
syntax, and plugin API compatibility. A run with `package_version` also checks third-party notices and builds the Windows
candidate ZIP. Every job in the run must pass in the same attempt. See [release evidence](release-candidates.md#prepare-before-tagging).

To run the PostgreSQL checks locally, set
`AZAMI_TEST_POSTGRES_ADMIN_URL` to a maintenance database on a disposable
cluster and set `AZAMI_TEST_POSTGRES_DISPOSABLE=1`. The URL must use
`postgres://` or `postgresql://`. Use a cluster configured for SCRAM password
authentication and a test user with permission to create databases and run
the migration fixtures, which include event triggers.
Configure local Unix socket connections to use `scram-sha-256` too.
Unix sockets and literal loopback addresses can omit TLS. For other
connections, set `sslmode=require`, `verify-ca`, or `verify-full` in the URL.
Name tests that require PostgreSQL with the `postgres_` prefix and mark them
with `#[ignore]` so the local workspace check can run without a database.
After the database target preflight, the PostgreSQL CI step selects those
tests across all workspace test binaries. Before running them, it compares
the selection with Nextest's inventory of ignored tests to catch omissions.
Nextest runs up to four of these tests at once so their pools and child
processes share the disposable service's 100 connection slots. The limit
applies only to the PostgreSQL group and leaves Nextest's overall test
parallelism at its default.
Register other ignored tests, such as opt-in benchmarks, by their exact
Nextest binary ID and test name in `NON_POSTGRES_IGNORED` in
[`xtask/src/main.rs`](../xtask/src/main.rs).

The preflight checks that the test user owns its new database and can
create objects in its empty public schema. Each test creates its own
database from `template0` and keeps one maintenance connection for cleanup.
The four CI slots therefore reserve up to four maintenance connections.
Tests that restart processes reuse their database for the duration of the
test. Cleanup errors fail the test. Discard the cluster after the run to
remove any fixtures left by interrupted test processes.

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
[independent E2E guide](independent-e2e.md).
See the [v0.0.3 release criteria](roadmap/v0-0-3.md#completion-criteria) and the
[historical v0.0.2 results](release/v0-0-2.md#second-machine-acceptance-status).

[Renovate](../.github/renovate.json) opens updates against `develop` for
local verification and manual merge. Major and Rust toolchain updates
also require dashboard approval.

Run `cargo update` from the workspace root so Cargo reads `.cargo/config.toml`.
Cargo looks for configuration from the current directory and its parents,
even when `--manifest-path` points to a manifest elsewhere.

For OpenSpec archive preparation, check that the target base
specification exists for each modified or removed requirement. Strict
validation of pending changes and eligibility to archive a dependent
change are separate checks. Archive the accepted change establishing
the base before the changes that modify it. See the
[Team lifecycle example](../openspec/changes/archive/2026-12-24-establish-formation-run-lifecycle/tasks.md).

## Rehearse restoring both sides of the Ledger cutover

Follow the [backup and restore rehearsal](operations/upgrade-v0-0-3.md#back-up-the-ledger-for-every-cutover-or-replacement)
with separate Ledger copies and the build that wrote each copy.
Current-baseline populated Event coverage lives in
[`baseline_encoding_tests`](../packages/storage/src/ledger/baseline_encoding_tests.rs).
The SQLite case runs in the default workspace check. The PostgreSQL case
runs in [CI with a disposable database](#continuous-integration).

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

Use the [independent end-to-end suite](independent-e2e.md) for an automated
isolated workflow or the [local SQLite trial](getting-started.md#try-a-local-sqlite-server)
for a walkthrough in a disposable login.

## Check documented commands for removed CLI syntax

`cargo xtask check-command-surface` checks public guides, help, and product
strings for removed commands and flags, private values, and host-specific names
outside the terminal adapter. `mise run check` also rejects obsolete examples.
Diagnostics identify the file, line, and removed form, with a total count.
The source scope and historical exclusions live in
[`xtask/src/command_surface.rs`](../xtask/src/command_surface.rs). Update current
instructions or archive historical records instead of adding per-line exceptions.

The command and private-value scans select paths from the Git index and read
the working-tree text. The private-value scan covers tracked Markdown,
Fluent messages, and skill YAML, including historical records. CI reads the
checked-out commit. Diagnostics report the file path, line, and kind of match,
with the matching text omitted. Use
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
