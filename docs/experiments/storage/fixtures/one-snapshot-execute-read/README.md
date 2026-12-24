# Reproduce Execute and full-history measurements

> Historical fixture source at `0f062f052`: [`docs/experiments/cli/fixtures/all-commands-census`](https://github.com/Miraius-LLC/azami/tree/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/cli/fixtures/all-commands-census), [`docs/experiments/storage/fixtures/one-snapshot-execute-read`](https://github.com/Miraius-LLC/azami/tree/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/storage/fixtures/one-snapshot-execute-read).

Use the [census fixture](../../../cli/fixtures/all-commands-census/README.md)
and the [experiment plan](../../one-snapshot-execute-read.md). Export
two disposable source archives from the baseline and candidate product
trees. In each archive apply the census overlay, followed by this
directory's instrument.ts. Build the release CLI and smoke harness once
per archive and record the Cargo build JSON as shown in the census
procedure. Use absolute paths to the pinned Bun and Rust tools from
the worktree so the archive needs no change to tool trust settings.

For the history decomposition, set AZAMI_PROFILE_HISTORY=1 when using
the census runner with the baseline and the base-1 mode. Keep the
HISTORY_PROFILE, HISTORY_SQL and HISTORY_KIND lines from the private
fixture output. Pass those numerical records to summarize-profile.ts.
The server and database are disposable. The selected database
path reads committed Events through the production range query.

For the paired comparison use the existing shared resource slot if
available and run compare.sh with the PostgreSQL 19 bin directory,
both build JSON files and a new output directory. Use a compatible
createdb on PATH. With the slot held, the script runs the four arms
serially. The overlay preserves the census seed, three Worker streams,
synthetic pane observations, output mode and arguments. It keeps the
five relevant census cases and version control, and adds a Team-scoped
Member show alongside the original implicit Member show case.

Review termination status and filter out any private output. Preserve
the numerical originals, environment and SHA-256 before cleaning up
the dedicated archive's synthetic CLI settings directories.

## Compare scoped JSON

Apply capture-scoped-json.ts after the two existing overlays in both
archives. Build the release smoke binaries and run the census
runner with AZAMI_CHECK_SCOPED_JSON=1, zero timed rounds and the
base-1 case. Pass the two private log files to compare-scoped-json.ts.
Record the two matching hashes. The script compares Task list
verbatim and preserves structure in Team show while normalizing
the disposable API port, generated Node IDs and observation times.
The original product-sources.sha256 identifies the measured
implementation at commit 2bf9a76d.
