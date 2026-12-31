# Releasing Azami

Use a clean Linux or macOS checkout and the tools in
[Development](development.md#set-up-and-check-a-checkout). Run preparation
from the repository root using the
[commit-before-tag procedure](release-candidates.md#prepare-before-tagging).
For release notes and other resolver examples below, use
[the resolver](../.config/develop-tools/resolve). It reads the version
and platform hashes from [the release configuration](../.config/develop-tools.json).
A fresh cache requires jq, curl 7.71 or later, tar, and either sha256sum or shasum.
Publishing also requires GitHub CLI with access to the repository.

Before publishing a build that includes a performance or latency trial,
check that the [record and index row](experiments/improvements/README.md)
are present and that the recorded decision matches the build. Apply
the same check to documentation-only releases of trial conclusions.
Regenerate both index levels with `cargo xtask decisions --write`.

To check that the release tool is available, run
`.config/develop-tools/resolve release release --help`.

## Development versions and the publication guard

Develop uses the upcoming version with `-dev`, initially `0.0.3-dev`.
Update the workspace version and every local workspace package entry in
`Cargo.lock` together. After publishing `0.0.3`, merge the commit tagged
`v0.0.3` into `develop` before bumping the workspace to `0.0.4-dev`.
Keep the published tag on its original commit and make the version bump
before further feature work. Numbered RC publication follows [Release candidates](release-candidates.md);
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

These commands require `dist` 0.34.0 on PATH and generate local YAML only.
`allow-dirty = ["ci"]` disables cargo-dist’s internal generated-CI equality
check during plan/build/host; otherwise the required guard makes even a
stable plan fail. The xtask copies tracked and nonignored source files into
a temporary directory and removes the setting only from that copy. It
compares the complete generated workflow with the publication guards and RC
publication overlay against the real workflow without writing the checkout. Successful `--write` uses
an atomic replacement of release.yml; failures or interruption during
generation leave both original files unchanged. Git metadata and ignored
build products are not copied; symbolic-link inputs are rejected. Run it
without concurrent source edits.
The overlay inserts the stable-or-numbered-RC version guard before dist
installation and,
after installation, the mandatory full-workflow check and approved Windows
candidate verification. Both run before any host or Release creation. It also
adds Windows asset checksum verification, plan validation for release tags, and
resumable RC publication.
Regeneration preserves these steps. If the generated workflow differs
from the checked-in file, the comparison fails before publishing. The Linux
job in [platform check](release-candidates.md#prepare-before-tagging) also runs
the full comparison with pinned dist.
Use this check instead of bare `dist generate --mode ci --check`, which
cannot account for the mandatory overlay. Do not publish regenerated YAML
that bypasses the guard. The workspace tests check the publication guards, RC
channel handling, ordering, the pre-release invocation and the scoped `allow-dirty` setting, so dropping a guard or its
verification step fails `mise run check`.

## v0.0.1 baseline

The [v0.0.1 release record](release/v0-0-1.md) documents the baseline.
Use the [later release procedure](#prepare-and-publish-later-releases)
for subsequent versions.

<a id="rehearse-without-publishing"></a>

## Preview a release without publishing

Use the `dist` version pinned in `Cargo.toml`. The
[cargo-dist release downloads](https://github.com/axodotdev/cargo-dist/releases)
provide the matching executable and checksum. From the checkout root,
generate and inspect the release plan locally.
Save the generated plan with the release checks.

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
`dist plan --tag=v0.0.3-rc.1 --output-format=json`. The selector does not
create a Git tag. The plan describes the expected artifacts and runners.
It leaves the archives and checksums to the build jobs.

Check the proposed tag against the local commit you plan to publish. Set
`release_commit` to the full SHA of the commit with the prepared version.
The command takes a tag name and commit independently and runs the same
version check as the pre-push hook.

```sh
mise exec -- cargo run --quiet --locked --package xtask -- \
  check-release-version v0.0.3-rc.1 "$release_commit"
```

A mismatch in the root workspace version or a workspace entry in
`Cargo.lock` stops a release-tag push. To preview curated release notes,
copy the reviewed `Unreleased` entries into one dated version section
such as `## 0.0.3-rc.1 (YYYY-MM-DD)` in the disposable checkout. Commit that
section locally, then use its commit SHA when
[rendering release notes](#release-notes).

Use local planning and version checks for this rehearsal. For a Windows ZIP,
use the [candidate workflow dispatch](release-candidates.md#prepare-before-tagging)
with the exact commit and package version. The resolver's `release check`
dispatch does not supply those candidate inputs. The resolver's
`release <version>` command creates a commit and an annotated tag and
advances local `main`. The `release push` command is part of publication.

## Prepare and publish later releases

For 0.0.3 and later, use [the commit-before-tag procedure](release-candidates.md#prepare-before-tagging)
for both candidates and stable releases. Stable preparation now commits the
version first and verifies that exact SHA before creating a release tag.

The earlier resolver procedure is preserved only in
[the historical release guide](https://github.com/Miraius-LLC/azami/blob/12d2e78f62759a8a1f20709c855af105c6a3fd10/docs/release.md#earlier-resolver-procedure).

### Publication checks

Keep these checks open until their results are recorded for the release.

- Bind the approved Windows candidate workflow run, attempt and ZIP digest
  to the annotated tag. Verify that publication refuses a mismatched run,
  commit, version, ZIP or attestation. Compare the retained and published
  ZIP and verify provenance on macOS, Linux and Windows. Follow the
  [tag and candidate procedure](release-candidates.md#prepare-before-tagging).
- After publishing the Server image, verify that its public tag resolves to
  the approved digest and can be pulled anonymously. Follow
  [image publication verification](operations/server.md#verify-and-publish-a-release-image).
- After publishing the stable v0.0.3 ZIP, submit its WinGet manifest and
  verify installation through the published channel when listed. Verify the
  official Homebrew tap and public mise archives for the same release.
  Homebrew and mise remain available during a WinGet catalog delay.

## Release assets

Starting with v0.0.3, the workflow publishes these archives and their corresponding
`.sha256` files to each versioned
[GitHub Release](https://github.com/Miraius-LLC/azami/releases).

| Platform | Archive | Build runner |
| --- | --- | --- |
| x86-64 Linux | `azami-x86_64-unknown-linux-gnu.tar.xz` | `ubuntu-22.04` |
| Apple silicon macOS | `azami-aarch64-apple-darwin.tar.xz` | `macos-15` |
| Windows x64 | `azami-x86_64-pc-windows-msvc.zip` | `windows-latest` (platform check) |

The release also includes cargo-dist's combined `sha256.sum` and
`dist-manifest.json` for the Unix assets. Windows uses its own sidecar and the
attestation from the [approved pre-tag candidate](release-candidates.md#prepare-before-tagging).
These are packaging targets. Use the [installation guide](getting-started.md#install-azami)
for available channels and the [Windows walkthrough](architecture/agent-and-shell-integration.md#try-the-installed-windows-worker)
for the supported seating and manual Task workflow.

On the release checkout, run `mise run third-party-notices` after
dependency or target changes and commit the generated
`THIRD-PARTY-NOTICES.txt` with those changes. Verify freshness with
`mise run third-party-notices -- --check`. The task needs Cargo and jq
and uses the version of cargo-about pinned in the mise configuration.
Regeneration also retrieves license texts pinned to upstream revisions.
Inspect each final archive for the project `LICENSE` and the generated
`THIRD-PARTY-NOTICES.txt` alongside the executable.

Download the `.tar.xz` archive for your platform and its matching
`.sha256` file into the same directory. Verify the archive with
`head -n 1 <archive>.sha256 | sha256sum -c` on Linux or
`head -n 1 <archive>.sha256 | shasum -a 256 -c` on macOS, replacing `<archive>` with
the full archive filename.

For public releases starting with v0.0.2, use an authenticated GitHub CLI to
verify the archive's build provenance as well. Use the exact tag of the
release you downloaded. The example verifies the Apple silicon archive.

```sh
tag=v0.0.3
archive=azami-aarch64-apple-darwin.tar.xz
repo=Miraius-LLC/azami
commit=$(gh api "repos/$repo/commits/$tag" --jq .sha) || exit 1
gh attestation verify "$archive" \
  --repo "$repo" \
  --signer-workflow "$repo/.github/workflows/release.yml" \
  --source-digest "$commit" \
  --source-ref "refs/tags/$tag"
```

On Linux, set `archive=azami-x86_64-unknown-linux-gnu.tar.xz` instead.
After the applicable checks succeed, extract the archive and keep its
directory layout intact. Add the directory containing the extracted `azami`
to your `PATH`, then run `azami --version`. Setup uses the bundled
`popup/` directory next to the executable to install the Herdr plugin.

For Windows, compare the SHA-256 from `Get-FileHash -Algorithm SHA256` on the
ZIP with its `.sha256` sidecar. Resolve the release tag to its source commit
and verify the approved platform-check provenance before extraction:

```powershell
$tag = 'v0.0.3'
$repo = 'Miraius-LLC/azami'
$commit = gh api "repos/$repo/commits/$tag" --jq .sha
$signer = "$repo/.github/workflows/platform-check.yml"
gh attestation verify azami-x86_64-pc-windows-msvc.zip --repo $repo --signer-workflow $signer --source-digest $commit
```

See [Getting started](getting-started.md#install-azami) for installation
options. The Homebrew tap uses the published archive and SHA-256 for the
selected platform.

### Verify mise installation on Linux

The mise GitHub backend uses the published
`azami-x86_64-unknown-linux-gnu.tar.xz` from the same GitHub Release.
It checks the archive digest and verifies GitHub artifact attestations when
available. Test with mise 2026.12.11 or later and an isolated mise configuration,
data, cache, and state directory.

Use [the Linux installation command](getting-started.md#use-mise-on-linux)
with the previous stable version, then repeat it with the exact version
being verified. Use `mise which azami` to check the selected executable and
`mise exec -- azami --version` to confirm each version. Verify uninstall when
introducing the channel or changing how it installs Azami.

## Switch Homebrew tap authentication to a GitHub App

The tap workflow uses a short-lived GitHub App installation token with
Contents write access to `homebrew-tap`. It logs which credential it uses.

1. Create a private GitHub App with repository Contents set to **Read and
   write**. Install it only on `homebrew-tap`.
2. Generate a private key for the App. In the Azami repository's GitHub
   Actions secrets, set `TAP_APP_ID` to the numeric App ID and
   `TAP_APP_PRIVATE_KEY` to the full PEM.
3. On the next stable release, confirm the workflow log reports GitHub App
   authentication and the tap's formula points to the new release. Follow
   the installation and upgrade checks below.
4. Once verified, revoke any legacy publisher token, remove its Actions
   secret, and delete any unused deploy key. See the
   [credential migration record](research/tap-credential.md) for timing.

During the transition only, while `HOMEBREW_TAP_TOKEN` is still valid and
configured, an administrator can remove either App secret and rerun the
failed tap job. GitHub reads repository secrets when a run is queued.
Confirm the log shows legacy authentication before relying
on it. If neither credential works, verify the published asset URLs and
SHA-256 hashes and submit the formula correction through the tap's normal
review process. Keep the original stable tag.

## Verify Homebrew installation and upgrade

Use the getting-started commands for the version being verified. The
current guide uses v0.0.3; for v0.0.2 installation or upgrade checks, use
the [v0.0.2 guide](https://github.com/Miraius-LLC/azami/blob/v0.0.2/docs/getting-started.md).

Before publishing, build the Linux and macOS candidate archives and their
checksum files with `dist build --tag <tag> --artifacts=local --target <target>`
in a prepared checkout. Use a temporary local tap
and an isolated Homebrew installation. Copy the formula template from the
asset verification step of the
[Homebrew update workflow](../.github/workflows/homebrew-bump.yml).
Fill in the candidate version, staged archive URLs, and their SHA-256
checksums, then save it as `Formula/azami.rb` in the local tap.
Check a fresh `brew install <tap>/azami`, then start a separate check with
the previous version installed and run `brew upgrade <tap>/azami` against
the candidate formula. For each check, record the archive checksum, the
installed version, and the CLI, server readiness, and Worker smoke results.
Use a disposable server configuration, fresh Ledger, and Worker credentials
for v0.0.3. The Homebrew upgrade verifies the binary installation. Start the
public v0.0.3 release on a fresh Ledger and archive the v0.0.2 deployment.
Identical migration histories can pass startup checks. Verify that the new
destination is separate using the [cutover guide](operations/upgrade-v0-0-3.md).

The [v0.0.3 cutover](adr/0013-fresh-ledger-release-cutover.md) also drops
v0.0.2 Rust plugin API compatibility. While v0.0.2 is the latest stable
tag, `cargo xtask check-plugin-compatibility` compares v0.0.3 builds
against `a942401d`, which includes the terminal boundary for plugins and
the removal of the old Claude delivery types. It keeps the minor-release
checks to catch further breaking changes. Once the `v0.0.3` tagged commit is reachable from `develop`, the
check uses the latest reachable stable tag again.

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
