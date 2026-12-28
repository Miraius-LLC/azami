# Release candidates

Use `0.0.3-dev` for daily development, `0.0.3-rc.1`, `0.0.3-rc.2`, … for
opt-in candidates, and `0.0.3` for stable. Candidate numbers are positive without
leading zeros and must increase; never reuse a published identity. After stable
publication, prepare the next planned development version, normally `0.0.4-dev`.
Dev, bare `-rc`, other suffixes and build metadata are not publication versions.

RCs are GitHub prereleases with explicit `--latest=false`. Homebrew remains
stable-only, there is no Azami shell installer, and image workflows skip RC tags.
Users needing an image can build from the exact candidate commit locally using
[container operations](operations/server.md). Stable image publication is unchanged.

## Prepare before tagging

These are future maintainer operations, not permission to publish. Every workflow
dispatch, tag, public upload and promotion needs separate owner authorization.
The external release resolver has not been certified for RC preparation; use this
explicit path instead of `release <version>` (which can create a tag too early).

1. In a clean release checkout, start from the reviewed commit on `develop`
   that the maintainer used for regular work. Copy
   [the candidate record template](release/candidate-template.md) into a
   version-specific record and fill the known evidence. Missing evidence remains
   explicitly unexecuted and blocks stable promotion.
2. Edit only `[workspace.package].version` in Cargo.toml to the next numbered RC.
   Run `cargo generate-lockfile --offline`. Review the lock diff: only local
   workspace versions may change. Reject unrelated dependency changes; do not
   publish a changed lock without review. Commit version, lock and notes before
   platform verification. Retain the full commit SHA as `release_commit`.
3. Run `mise run check`, then `cargo xtask require-release-version v0.0.3-rc.1
   "$release_commit"` and `dist plan --tag=v0.0.3-rc.1 --output-format=json > plan.json`.
   Validate with `bash .config/release/check-plan.sh plan.json v0.0.3-rc.1`.
   Planning creates no release or tag. Save plan evidence outside the source tree.
4. Once authorized, make that commit available on a candidate branch and dispatch
   **platform check** on that branch with `expected_commit` equal to its full SHA.
   Each job verifies its checkout against that SHA. Require successful macOS,
   Windows MSVC, and Linux with PostgreSQL 19 in the same workflow attempt.
   Save both the completed run and the jobs for that attempt:

   ```sh
   gh api repos/OWNER/REPO/actions/runs/RUN_ID > platform-run.json
   attempt=$(jq -er '.run_attempt' platform-run.json)
   gh api "repos/OWNER/REPO/actions/runs/RUN_ID/attempts/$attempt/jobs" > platform-jobs.json
   bash .config/release/check-evidence.sh "$release_commit" platform-run.json platform-jobs.json
   ```

   A failed, skipped, or missing platform blocks tagging. After a failure,
   start a new complete dispatch or rerun all jobs for the same commit.
   For Windows package qualification, also set `package_version` to the
   committed stable or numbered RC version, without a leading `v`. The
   Windows candidate job runs on a branch in the source repository after
   all three platform checks succeed. Leave the input blank for a
   checks-only dispatch. Require the package job to succeed in the same
   attempt when qualifying a Windows package.

   Download `windows-candidate-<run_id>-<run_attempt>` from that run. It
   contains `azami-x86_64-pc-windows-msvc.zip`, its `.sha256` sidecar, and
   `windows-candidate.json` with `run_id`, `run_attempt`, `commit`,
   `version`, `sha256`, and `authenticode`. The ZIP
   contains `azami.exe`, `LICENSE`, and `THIRD-PARTY-NOTICES.txt` at its root.
   The v0.0.3 decision is to distribute the executable unsigned (2026-12-28).
   The candidate workflow checks that status before packaging. Verify the
   retained ZIP's checksum and attestation against the candidate source SHA
   before using it for local-manifest install and upgrade. Preserve the run
   ID, attempt and final ZIP SHA-256 from the approved installation evidence.
5. Only after successful exact-SHA evidence and explicit publication approval,
   create the annotated version tag on `release_commit`. For both RC and
   stable, include these three lines once each in the annotation, replacing
   the placeholders with the approved values:

   ```text
   Windows-Candidate-Run: <run ID>
   Windows-Candidate-Attempt: <attempt number>
   Windows-Candidate-SHA256: <64 lowercase hex digits>
   ```

   The pre-push check validates the annotation on release commits that
   include the Windows publication gate. Review the approved values before
   pushing the tag. The Release workflow uses
   that exact run and attempt to get the Windows ZIP. It checks the annotated
   commit, all four successful jobs in the same attempt, recorded version
   and hashes, and the invocation in the verified provenance before creating
   a Release. Rerun all jobs to qualify a new attempt. The retained ZIP and
   checksum are published alongside the Unix archives. Inspect all three
   archives, checksums and attestations. For an RC, also verify prerelease
   status, unchanged stable latest and unchanged tap, and skipped image
   checks and publication.

The release workflow uses the repository's generated-workflow overlay. Follow
the [release guide](release.md#development-versions-and-the-publication-guard)
for the pinned dist version and the regeneration and verification commands.
The workflow validates committed versions before any
hosting step, validates plan/final classification, and does not call dist hosting
for RCs. Both Homebrew gates remain stable-only.

## Install an exact candidate

After publication, download the selected version's archive and checksum into a
new directory; never overwrite Homebrew-managed files. For macOS Apple Silicon:

```sh
version=0.0.3-rc.1
archive=azami-aarch64-apple-darwin.tar.xz
url="https://github.com/Miraius-LLC/azami/releases/download/v$version"
curl --fail --location --proto '=https' --proto-redir '=https' -O "$url/$archive"
curl --fail --location --proto '=https' --proto-redir '=https' -O "$url/$archive.sha256"
shasum -a 256 -c "$archive.sha256"
gh attestation verify "$archive" --repo Miraius-LLC/azami
tar -xJf "$archive"
```

On x86-64 Linux use `azami-x86_64-unknown-linux-gnu.tar.xz` and `sha256sum -c`.
Inspect the extracted layout and invoke that directory's `azami --version` by
absolute path. Require the exact RC version and match attestation provenance to
the candidate commit before replacing anything. Record hashes and results.
Do not use `/latest/` URLs or assume an RC image exists.

## Resume a partial publication

Preserve the original workflow artifacts, checksums and candidate commit. After
separate authorization, rerun failed Release jobs using those retained artifacts.
The RC publisher resolves the public tag commit, verifies prerelease/non-draft
metadata, and compares every already-present asset's API SHA-256 digest before
uploading only missing files. It never uses `--clobber`. On a lost response,
a later approved retry can complete missing uploads or return a verified no-op.
Missing digest evidence, API failures, changed metadata or changed bytes stop
publication. Use a new release version for changed content.

For stable releases, the Release workflow sends all assets to
`gh release create` after verification. An existing release or draft stops
creation and requires maintainer review. Do not move a published tag or
delete and recreate its release. If retained artifacts expired, compare any
rebuilt archives with the published bytes before deciding how to proceed.
Record an incomplete or uncertain publication as partial.

## Promote and recover

Before stable promotion, record the dates, commits, actual work, outcomes,
and failures from the maintainer's regular use of both the `develop` build
and the installed numbered RC. Stable promotion also requires independent
review, platform and compatibility results for the exact build, successful
archive installation, confirmation that the prerelease leaves GitHub Latest
and Homebrew unchanged, and resolution of every blocker. Missing or
unexecuted mandatory evidence blocks promotion. Owner approval must be explicit.
Functional changes require another RC. Prepare a stable version/lock/notes commit,
review its diff against the accepted RC, repeat the pre-tag exact-SHA checks above,
then obtain stable publication approval. Rebuild stable artifacts; never relabel
RC binaries or change an RC Release into a stable Release. Run fresh version,
readiness and Worker smoke checks on the stable artifacts.

Use matching server, Worker, and CLI builds during RC acceptance. Start the
v0.0.3 line on a fresh Ledger. Record the candidate's schema generation,
activated Events, and matching configuration and toolchain. Treat a return
to v0.0.2 as a separate deployment with its preserved Ledger and artifacts.

Before either direction: pause commands, resolve uncertain Team/Task creations
with the originating toolchain and original command identity, and inspect status
and reports. Empty reports do not prove creation failed. Stop Workers, then server;
take consistent database and protected configuration/Worker-state/launcher/Formation
backups following [server operations](operations/server.md). Never copy only a
live SQLite main file. Keep tokens out of release evidence.

For RC-to-final, declare Ledger reuse for the exact candidate. Preserve data
only after the final readers replay RC-written Events on disposable SQLite
and PostgreSQL copies. Start the server, verify readiness, then start matching
Workers and CLI sessions. For RC-to-v0.0.2, preserve RC data separately and
use the preserved v0.0.2 Ledger, configuration, and binaries. If restoring
that Ledger from backup, confirm its cutoff and obtain acceptance of any
lost records first. Keep external work separate from database restoration.
See the [cutover guide](operations/upgrade-v0-0-3.md).
