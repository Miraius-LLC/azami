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
   GitHub Release and uploads its assets, edit the release body for readers.
   Add any missing upgrade instructions and user-facing changes from the
   release record. Keep the download and installation details. Confirm
   that the tag, release notes, archives, and checksums are publicly
   accessible, and verify both archive attestations using the commands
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

After creating a later release locally, read its generated notes with
`.config/develop-tools/resolve release release-notes v0.0.2`, replacing
the example tag with the new tag. To render notes for a fixed range, run
`.config/develop-tools/resolve release release-notes render --from v0.0.1 --to RELEASE_COMMIT_SHA --tag v0.0.2 --no-ai`.
Use the previous tag, the full SHA of the version commit that contains
the generated dated subsection, and the planned tag name. The
`--no-ai` render can run before creating the tag if the version
section is already present in the commit.

Edit the draft for readers upgrading to this version.

- If you publish a preview, link to it from the previous version's notes. When the previewed version ships, remove that link and update the preview page to become the final release notes.
- Start with one paragraph that explains the release theme and what the
  upgrade changes for readers. Mention migration or other action when needed.
- Use level-three headings for relevant groups, such as Features, Fixes,
  Performance (same output), Robustness, and Docs.
- Start each bullet with a bold lowercase scope, such as **cli** or
  **server**. Describe the new behavior in one present-tense sentence and
  link the pull request or commit behind it.
- Keep the notes free of emoji and fenced code blocks.

## Known limitations in v0.0.2

See the [v0.0.2 release record](release/v0-0-2.md#known-limitations) for
the limitations of the native Delivery routes.

## Release records

Store the public record for each published version at
`docs/release/v{major}-{minor}-{patch}.md`. For example, use
`docs/release/v0-0-2.md` for `v0.0.2`.

1. Explain what changed, what readers gain, and where to find installation
   and usage instructions. Group the changes by feature.
2. Keep upgrade requirements and known limitations visible.
3. Include measurements that help readers understand the change and link
   to the public evidence. Keep check histories and reproduction details
   in [experiment records](experiments/README.md).
