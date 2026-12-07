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

## Prepare and publish later releases

1. On `develop`, prepare the version's [release record](#release-records)
   and land it. Run the usual workspace checks, then run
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
   `main`, and creates the annotated tag.
3. Run `.config/develop-tools/resolve release release push`. This pushes
   `develop` and `main`, waits for CI on the `main` release commit, and
   pushes the tag after CI succeeds. If the checks fail, resolve the issue
   on `develop` before retrying.
   A stable version tag such as `v0.0.2` updates the Homebrew source
   formula when it matches the tagged commit's Cargo version and is newer
   than the formula's current version.
4. After the [release workflow](../.github/workflows/release.yml) creates the
   GitHub Release and uploads its assets, edit the release body for readers.
   Keep the download and installation details.

## Release assets

The workflow attaches azami archives for `x86_64-unknown-linux-gnu` and
`aarch64-apple-darwin` and their SHA-256 checksums to each versioned
[GitHub Release](https://github.com/Miraius-LLC/azami/releases). Private
release assets require repository access.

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
the generated subsection, and the new tag.

Edit the draft for readers upgrading to this version.

- Start with one paragraph that explains the release theme and what the
  upgrade changes for readers. Mention migration or other action when needed.
- Use level-three headings for relevant groups, such as Features, Fixes,
  Performance (same output), Robustness, and Docs.
- Start each bullet with a bold lowercase scope, such as **cli** or
  **server**. Describe the new behavior in one present-tense sentence and
  link the pull request or commit behind it.
- Keep the notes free of emoji and fenced code blocks.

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
