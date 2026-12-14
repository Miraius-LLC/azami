# Releasing Azami

Use a clean checkout and the tools in
[Development](development.md#set-up-and-check-a-checkout). Run the release
commands from the repository root through
[the resolver](../.config/develop-tools/resolve). The resolver reads the version
and platform hashes from [the release configuration](../.config/develop-tools.json).
A fresh cache requires jq, curl 7.71 or later, tar, and either sha256sum or shasum.
Publishing also requires GitHub CLI with access to the repository.

Before shipping a candidate containing a performance or latency trial,
check that the [record and index row](experiments/improvements/README.md)
are present and that the recorded decision matches the candidate. Apply
the same check to documentation-only releases of trial conclusions.
Regenerate both index levels with `cargo xtask decisions --write`.

To check that the release tool is available, run
`.config/develop-tools/resolve release release --help`.

## Development versions and the publication guard

Develop uses the upcoming version with `-dev`, initially `0.0.3-dev`.
Update the workspace version and every local workspace package entry in
`Cargo.lock` together. After publishing `0.0.3`, make the follow-up develop
version commit `0.0.4-dev` before further feature work, without moving the
published tag. Numbered RC publication follows [Release candidates](release-candidates.md);
RC images are not published.

The release workflow validates the selected tag and committed Cargo
versions immediately after checkout, before `dist host --steps=create` or
GitHub Release creation. It requires a stable `vMAJOR.MINOR.PATCH` or numbered `vMAJOR.MINOR.PATCH-rc.N` tag,
matching workspace version and matching workspace lock entries. Dev and unsupported
tags, mismatches, missing entries and unreadable version data stop the
publishing path. Local pre-push checks are supplemental; nonpublishing PR
plans can still inspect a development version.

The pinned cargo-dist version has no setup hook before its plan creation
step. Regenerate the workflow through the repository's small overlay:

```sh
cargo xtask release-workflow --write
cargo xtask release-workflow
```

These commands require `dist` 0.33.0 on PATH and generate local YAML only.
`allow-dirty = ["ci"]` disables cargo-dist’s internal generated-CI equality
check during plan/build/host; otherwise the required guard makes even a
stable plan fail. The xtask copies tracked and nonignored source files into
a temporary directory and removes the setting only from that copy. It
compares the complete generated workflow plus both overlay steps against
the real workflow without writing the checkout. Successful `--write` uses
an atomic replacement of release.yml; failures or interruption during
generation leave both original files unchanged. Git metadata and ignored
build products are not copied; symbolic-link inputs are rejected. Run it
without concurrent source edits.
The overlay inserts the stable-version guard before dist installation and
the mandatory full-workflow check after installation, before any host or
Release creation. Both steps are preserved by regeneration; template drift
fails closed. The normal CI workflow also installs pinned dist and runs the
same full comparison on the checked-out source.
Use this check instead of bare `dist generate --mode ci --check`, which
cannot account for the mandatory overlay. Do not publish regenerated YAML
that bypasses the guard. The workspace test checks both overlay steps, their ordering, the normal CI
invocation and the scoped `allow-dirty` setting, so dropping a guard or its
verification step fails `mise run check`.

## v0.0.1 baseline

The [v0.0.1 release record](release/v0-0-1.md) documents the baseline.
Use the [later release procedure](#prepare-and-publish-later-releases)
for subsequent versions.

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

For 0.0.3 and later, use [the commit-before-tag procedure](release-candidates.md#prepare-before-tagging)
for both candidates and stable releases. The older resolver flow below checks
develop before making a version commit and is not sufficient candidate evidence.

### Earlier resolver procedure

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
2. Set `version` to the chosen version number without the tag prefix, then run
   `.config/develop-tools/resolve release release "$version"`. The
   [release configuration](../.config/develop-tools.json) selects AI-generated
   notes in English for a public audience. The command makes at most one
   AI request. If AI is unavailable or its response cannot be used, the
   configured fallback uses the generated version subsection in
   `CHANGELOG.md` when `release.changelog` is `git-log`. The command
   records the fallback reason code in
   `release-notes-fallback.jsonl` under the common Git directory, available
   through `git rev-parse --git-common-dir`. If the log cannot be written,
   the command reports a warning.

   With `release.changelog` set to `git-log`, the command generates a
   dated version subsection under the month's `## YYYY-MM` heading from
   commit subjects since the previous release tag. Keep `changelogStamp`
   disabled in this mode. The command updates the declared Cargo version
   files, commits the changes, fast-forwards `main`, and creates the
   annotated tag using the generated notes. Read the local tag annotation
   with `git tag -l --format='%(contents)' "v$version"` and compare it
   with the version's release record before pushing the tag. Finalize the
   annotation locally before publishing.
3. Confirm that the Azami repository and its Homebrew tap are both public
   before pushing the release tag. Then run
   `.config/develop-tools/resolve release release push`. This pushes
   `develop` and `main`, waits for CI on the `main` release commit, and
   pushes the tag after CI succeeds. The release workflow publishes GitHub
   artifact attestations before creating the release. If the checks fail,
   resolve the issue on `develop` before retrying.
   After the release and its assets are published, cargo-dist calls the
   [Homebrew update workflow](../.github/workflows/homebrew-bump.yml).
   It verifies the stable tag and the published checksums, then writes
   the archive formula to the tap. If the Azami repository was private
   when the tag was pushed, the workflow skips the tap update and explains
   the reason in the job summary. If the tap update fails after publication,
   select **Re-run failed jobs** in that workflow run. This retries the
   formula update against the existing release and preserves any archive
   formula for the same or a newer version.
4. After the [release workflow](../.github/workflows/release.yml) creates the
   GitHub Release and uploads its assets, use the version's
   `docs/release/vX-Y-Z.md` as the main content of the release body. Put a
   link to the detailed notes at the top. Rewrite repository-relative
   links and section links as absolute GitHub URLs pinned to the published
   tag, preserving relevant fragments. The detailed notes URL follows
   `https://github.com/Miraius-LLC/azami/blob/vX.Y.Z/docs/release/vX-Y-Z.md`.
   For repository-relative images, including HTML `img` sources, use
   `https://raw.githubusercontent.com/Miraius-LLC/azami/vX.Y.Z/PATH`
   with the image's repository path and any existing fragment. Keep cargo-dist's
   download and installation instructions. Confirm that the tag, release
   notes, archives, and checksums are publicly accessible, and verify both
   archive attestations using the commands
   below. In a follow-up commit on `develop`, add any missing shipped
   entries to the dated version section of `CHANGELOG.md` and remove those
   entries from `Unreleased`. Leave entries for future versions in
   `Unreleased` and keep the published tag at its original commit.
5. Run the [published Homebrew verification](#verify-homebrew-installation-and-upgrade)
   after the formula update, and record the result for this version.

## Release assets

The workflow publishes these archives and their corresponding
`.sha256` files to each versioned
[GitHub Release](https://github.com/Miraius-LLC/azami/releases).

| Platform | Archive | Build runner |
| --- | --- | --- |
| x86-64 Linux | `azami-x86_64-unknown-linux-gnu.tar.xz` | `ubuntu-22.04` |
| Apple silicon macOS | `azami-aarch64-apple-darwin.tar.xz` | `macos-15` |

The release also includes the combined `sha256.sum` and the workflow's
`dist-manifest.json`.

On the release checkout, run `mise run third-party-notices` after
dependency or target changes and commit the generated
`THIRD-PARTY-NOTICES.txt` with those changes. Verify freshness with
`mise run third-party-notices -- --check`. The task needs Cargo and jq
and uses the version of cargo-about pinned in the mise configuration.
Regeneration also retrieves license texts pinned to upstream revisions.
Inspect both final archives for the project `LICENSE` and the generated
`THIRD-PARTY-NOTICES.txt` alongside the executable.

Download the `.tar.xz` archive for your platform and its matching
`.sha256` file into the same directory. Verify the archive with
`sha256sum -c <archive>.sha256` on Linux or
`head -n 1 <archive>.sha256 | shasum -a 256 -c` on macOS, replacing `<archive>` with
the full archive filename.

For public releases starting with v0.0.2, use an authenticated GitHub CLI to
verify the archive's build provenance as well. Use the exact tag of the
release you downloaded. The example verifies the Apple silicon archive.

```sh
tag=v0.0.2
archive=azami-aarch64-apple-darwin.tar.xz
gh attestation verify "$archive" \
  --repo Miraius-LLC/azami \
  --signer-workflow Miraius-LLC/azami/.github/workflows/release.yml \
  --source-ref "refs/tags/$tag"
```

On Linux, set `archive=azami-x86_64-unknown-linux-gnu.tar.xz` instead.
After the applicable checks succeed, extract the archive, place `azami` in
a directory already on your `PATH`, and run `azami --version`.

See [Getting started](getting-started.md#install-azami) for installation
options. The Homebrew formula uses the published `.tar.xz` archive and
its SHA-256 for the selected platform.

## Verify Homebrew installation and upgrade

Before publishing, build the candidate archives and their checksum files
with `dist build --tag <tag> --artifacts=local --target <target>` in a
prepared checkout for each supported target. Use a temporary local tap
and an isolated Homebrew installation. Copy the formula template from the
asset verification step of the
[Homebrew update workflow](../.github/workflows/homebrew-bump.yml).
Fill in the candidate version, staged archive URLs, and their SHA-256
checksums, then save it as `Formula/azami.rb` in the local tap.
Check a fresh `brew install <tap>/azami`, then start a separate check with
the previous version installed and run `brew upgrade <tap>/azami` against
the candidate formula. For each check, record the archive checksum, the
installed version, and the CLI, server readiness, and Worker smoke results.
Use a disposable server configuration, Ledger, and Worker credentials.

After publishing, wait for the official formula update and verify its
versioned URLs and SHA-256 hashes against both GitHub Release archives.
Repeat the fresh install and upgrade using the official tap from an
isolated Homebrew setup without GitHub credentials. In both cases, compare
`brew list --versions azami` and the installed `azami --version` with the
release version. Run the
[local server and Worker smoke checks](getting-started.md#start-a-local-server)
using the installed executable. Record this result under the published
version. The temporary tap rehearsal is evidence for the candidate build.

## Release notes

Use the local tag annotation to review the notes that travel with the
tag. If you recreate the local tag to edit its annotation before pushing,
pass `--cleanup=verbatim` to `git tag` to preserve Markdown headings, then
read the annotation again. Use short scoped bullets and level-three
headings where helpful. Keep it free of emoji and fenced code blocks.

To display the deterministic CHANGELOG extract for an existing tag,
run `.config/develop-tools/resolve release release-notes "$tag"` with
`tag` set to the version's full tag name. For a fixed range, use the
previous tag, full SHA of the version commit for `--to`, and planned
tag name.

```sh
.config/develop-tools/resolve release release-notes render \
  --from "$previous_tag" --to "$release_commit" --tag "$tag" --no-ai
```

The fixed-range preview reads the dated version subsection once it exists
in the specified commit.

If you publish a preview, link to it from the previous version's notes.
When the previewed version ships, remove that link and update the preview
page to become the final release notes.

## Known limitations in v0.0.2

See the [v0.0.2 release record](release/v0-0-2.md#known-limitations) for
the limitations of the native Delivery routes.

## Release records

Store the public record for each published version at
`docs/release/v{major}-{minor}-{patch}.md`. For example, use
`docs/release/v0-0-2.md` for `v0.0.2`.

1. Start with the release theme and explain what changed, what readers gain,
   and where to find installation and usage instructions. Group changes by
   feature and link the relevant pull requests or commits.
2. Keep upgrade requirements and known limitations visible.
3. Include measurements that help readers understand the change and link
   to the public evidence. Keep check histories and reproduction details
   in [experiment records](experiments/README.md).
