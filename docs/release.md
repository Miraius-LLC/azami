# Releasing azami

Use a clean checkout and the tools in
[Development](development.md#set-up-and-check-a-checkout). Run the release
commands from the repository root through
[the resolver](../.config/develop-tools/resolve). The resolver reads the version
and platform hashes from [the release configuration](../.config/develop-tools.json).
A fresh cache requires jq, curl 7.71 or later, tar, and either sha256sum or shasum.
Publishing also requires GitHub CLI with access to the repository.

Run `cargo xtask decisions --write` and commit the refreshed decision index only
during release preparation.

To check that the release tool is available, run
`.config/develop-tools/resolve release release --help`.

## First private release (v0.0.1)

The first release establishes a baseline in the private repository. The
first public release requires
[Phase 1 acceptance](adr/0007-phase-1-scope-and-central-server.md#phase-1-acceptance).

1. Prepare the agreed `develop` contents for the baseline. Change the
   workspace version in `Cargo.toml` from `0.1.0` to `0.0.1` and refresh
   the matching workspace entries in `Cargo.lock`. Derive user-facing
   [changelog entries](../CHANGELOG.md) from the commit subjects under
   monthly `## YYYY-MM` headings. Mark each entry with `YYYY-MM-DD/⏳`.
   Write the [v0.0.1 release record](release/v0-0-1.md) directly. This
   baseline uses its curated monthly changelog and the manual tag step
   below. Later releases generate their own dated subsections from Git
   history.
2. In the one-time history reset, make a single commit with no parent
   from the prepared `develop` tree. After approval, publish that same
   root commit on both `main` and `develop`. Carry out this transition
   while the repository is private and coordinate it with anyone who has
   an existing checkout.
3. Run `.config/develop-tools/resolve release release check` to dispatch
   the [platform check](../.github/workflows/platform-check.yml) for that
   commit on `origin/develop` and wait for Linux and macOS to pass. Verify
   that [CI on `main`](../.github/workflows/ci.yml) also succeeds for the
   same root commit SHA.
4. After all checks succeed, push only the `v0.0.1` tag for the verified
   root commit.

The release workflow also builds and uploads the assets for `v0.0.1`.
Add the baseline notes to its GitHub Release when the workflow succeeds.

Later releases follow the fast-forward process below.

## Rehearse without publishing

Use the `dist` version pinned in `Cargo.toml`. The
[cargo-dist release downloads](https://github.com/axodotdev/cargo-dist/releases)
provide the matching executable and checksum. From the checkout root,
generate the same plan as the pull request release job and inspect it.
Keep the resulting file with the rehearsal evidence.

```sh
plan=$(mktemp)
dist plan --output-format=json > "$plan" &&
  jq -r '.announcement_tag, (.artifacts | keys[]),
         (.ci.github.artifacts_matrix.include[] | [.runner, (.targets | join(","))] | @tsv)' "$plan"
```

The plan selects the version in the manifests. To rehearse the next
version before the bump lands, use a disposable checkout with matching
workspace versions in `Cargo.toml` and `Cargo.lock`. Pass the planned
tag as a selector, for example
`dist plan --tag v0.0.2 --output-format=json`. The selector does not
create a Git tag. The plan describes the expected artifacts and runners.
It leaves the archives and checksums to the build jobs.

Check the proposed tag against a local candidate commit. Set
`release_commit` to the full SHA of the commit with the prepared version.
The command takes a tag name and commit independently and runs the same
version check as the pre-push hook.

```sh
mise exec -- cargo run --quiet --locked --package xtask -- \
  check-release-version v0.0.2 "$release_commit"
```

A mismatch in the root workspace version or a workspace entry in
`Cargo.lock` stops a release-tag push. To preview curated release notes,
copy the reviewed `Unreleased` entries into one dated version section
such as `## 0.0.2 (YYYY-MM-DD)` in the disposable checkout. Commit that
section locally, then use its commit SHA when
[rendering release notes](#release-notes).

Use local planning and version checks for this rehearsal. The resolver's
`release check` command dispatches GitHub Actions. The resolver's
`release <version>` command creates a commit and an annotated tag
and advances local `main`. The `release push` command is part of
publication.

## Prepare and publish later releases

1. On `develop`, prepare and land the version's
   [release record](#release-records) before running the version
   command. Copy the reviewed upgrade instructions and user-facing
   changes from `Unreleased` into that record so they are present in
   the tagged checkout. Keep the `Unreleased` entries for comparison
   until publication. Run the usual workspace checks, then run
   `.config/develop-tools/resolve release release check`. This dispatches
   the [platform check](../.github/workflows/platform-check.yml) for the
   current commit on `origin/develop` and waits for Linux and macOS to pass.
   The release check also compares the public API of `azami-plugin` with
   the latest stable release tag in the checked commit's history. It skips
   this comparison when no baseline exists, as for the first release.
2. Prepare the version locally with
   `.config/develop-tools/resolve release release 0.0.2 --no-ai`, replacing
   `0.0.2` with the chosen version. With `release.changelog` set to
   `git-log`, the command generates a dated version subsection under
   the month's `## YYYY-MM` heading from commit subjects since the previous
   release tag. It uses the generated subsection for the tag annotation.
   Keep `changelogStamp` disabled in this mode. The command also updates
   the declared Cargo version files, commits the changes, fast-forwards
   `main`, and creates the annotated tag. Compare the generated notes
   with the release record. Use that record to prepare additions for the
   GitHub Release body if the generated notes omit reviewed details.
3. Run `.config/develop-tools/resolve release release push`. This pushes
   `develop` and `main`, waits for CI on the `main` release commit, and
   pushes the tag after CI succeeds. If the checks fail, resolve the issue
   on `develop` before retrying.
   The [Homebrew update workflow](../.github/workflows/homebrew-bump.yml)
   also starts on the tag push. It resolves the tagged commit, requires
   a stable version that matches the manifest and lockfile, and compares
   it with the tap's current formula tag. The workflow creates a missing
   formula or updates an older one on the tap's `main` through its deploy
   key. The source formula pins both the release tag and the commit SHA
   and builds with Cargo.
4. After the [release workflow](../.github/workflows/release.yml) creates the
   GitHub Release and uploads its assets, edit the release body for readers.
   Add any missing upgrade instructions and user-facing changes from the
   release record. Keep the download and installation details. In a
   follow-up commit on `develop`, add any missing shipped entries to the
   dated version section of `CHANGELOG.md` and remove those shipped
   entries from `Unreleased`. Leave entries for future versions in
   `Unreleased` and keep the published tag at its original commit.

## Release assets

The workflow publishes these archives and their corresponding
`.sha256` files to each versioned
[GitHub Release](https://github.com/Miraius-LLC/azami/releases).

| Platform | Archive | Build runner |
| --- | --- | --- |
| x86-64 Linux | `azami-x86_64-unknown-linux-gnu.tar.xz` | `ubuntu-22.04` |
| Apple silicon macOS | `azami-aarch64-apple-darwin.tar.xz` | `macos-15` |

The release also includes the combined `sha256.sum` and the workflow's
`dist-manifest.json`. Private release assets require repository access.

Download the `.tar.xz` archive for your platform and its matching
`.sha256` file into the same directory. Verify the archive with
`sha256sum -c <archive>.sha256` on Linux or
`head -n 1 <archive>.sha256 | shasum -a 256 -c` on macOS, replacing `<archive>` with
the full archive filename. If verification succeeds, extract the archive,
place `azami` in a directory already on your `PATH`, and run
`azami --version`.

While the repository is private, Homebrew builds azami from the source
formula. The Git client on the installation machine needs SSH read access
to the azami repository. Once the archives are publicly downloadable,
update the tap's formula to install each platform's archive using its
SHA-256 checksum, and retire the workflow that updates the source formula.

## Release notes

After creating a later release locally, read its generated notes with
`.config/develop-tools/resolve release release-notes v0.0.2`, replacing
the example tag with the new tag. To render notes for a fixed range, run
`.config/develop-tools/resolve release release-notes render --from v0.0.1 --to RELEASE_COMMIT_SHA --tag v0.0.2 --no-ai`.
Use the previous tag, the full SHA of the version commit that contains
the generated dated subsection, and the planned tag name. The
`--no-ai` render can run before creating the tag if the version
section is already present in the commit.

Edit the draft for readers upgrading to this version.

- Start with one paragraph that explains the release theme and what the
  upgrade changes for readers. Mention migration or other action when needed.
- Use level-three headings for relevant groups, such as Features, Fixes,
  Performance (same output), Robustness, and Docs.
- Start each bullet with a bold lowercase scope, such as **cli** or
  **server**. Describe the new behavior in one present-tense sentence and
  link the pull request or commit behind it.
- Keep the notes free of emoji and fenced code blocks.

## Known limitations in v0.0.2

Codex native delivery passes the Message body and correlation token in
process arguments that other OS users on the same host may see with
`ps`. Do not use this route on hosts shared with other OS users. See
[Delivery and state](adr/0004-delivery-and-state.md#known-limitations-in-v002).

## Release records

Store the public record for each published version at
`docs/release/v{major}-{minor}-{patch}.md`. For example, use
`docs/release/v0-0-2.md` for `v0.0.2`.

1. Open with what readers can do in this version and how to install or
   upgrade it. Link to the release and the relevant installation
   instructions.
2. Add a table of user-visible changes with their impact and links to the
   pull requests, commits, or other evidence.
3. Include a results table when measurements are available. Put comparison
   scope, measurement conditions, and what was verified in a short section
   after the reader-facing material. Use public evidence for references.
