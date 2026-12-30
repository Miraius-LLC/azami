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
2. Set `[workspace.package].version` in Cargo.toml to the next numbered RC
   or to the stable version when preparing an approved RC's promotion.
   Run `cargo generate-lockfile --offline`. Review the lock diff: only local
   workspace versions may change. Reject unrelated dependency changes; do not
   publish a changed lock without review. Commit version, lock and notes before
   platform verification. Retain the full commit SHA as `release_commit`.
3. Set `tag` to the planned tag, such as `v0.0.3-rc.1` or `v0.0.3`.
   Run `mise run check`, then `cargo xtask require-release-version "$tag"
   "$release_commit"` and `dist plan --tag="$tag" --output-format=json > plan.json`.
   Validate with `bash .config/release/check-plan.sh plan.json "$tag"`.
   Planning creates no release or tag. Save plan evidence outside the source tree.
4. Once authorized, make that commit available on a candidate branch and dispatch
   **platform check** on that branch with `expected_commit` equal to its full SHA.
   Set `candidate_branch` to the published branch containing that commit. The
   workflow must also exist on the repository's default branch for manual
   dispatch. To qualify a Windows ZIP, set `package_version` to the committed
   stable or numbered RC version without the leading `v`:

   ```sh
   gh workflow run platform-check.yml --ref "$candidate_branch" \
     -f "expected_commit=$release_commit" -f "package_version=${tag#v}"
   ```

   Omit `package_version` for a checks-only dispatch. Record the run ID and
   attempt from the selected run. Set `run_id` and `attempt` to those values
   and save the completed attempt and its jobs:

   ```sh
   run_api="repos/OWNER/REPO/actions/runs/$run_id/attempts/$attempt"
   gh api "$run_api" > platform-run.json
   gh api "$run_api/jobs" > platform-jobs.json
   bash .config/release/check-evidence.sh "$release_commit" platform-run.json platform-jobs.json
   ```

   The script checks the three platform jobs and permits an absent or skipped
   ZIP job for checks-only runs. For ZIP qualification, require all four jobs
   (Linux with PostgreSQL 19, macOS, Windows MSVC, and Windows candidate ZIP)
   to finish with `completed` and `success` on the same SHA and attempt.
   After a failure, start a new complete dispatch or rerun all jobs for the same
   commit. A failed-jobs-only rerun cannot qualify the package.

   Download `windows-candidate-<run_id>-<run_attempt>` from that run. It
   contains `azami-x86_64-pc-windows-msvc.zip`, its `.sha256` sidecar, and
   `windows-candidate.json` with `run_id`, `run_attempt`, `commit`,
   `version`, `sha256`, and `authenticode`. The ZIP
   contains `azami.exe`, `LICENSE`, and `THIRD-PARTY-NOTICES.txt` at its root.
   The v0.0.3 decision is to distribute the executable unsigned (2026-12-28).
   The candidate workflow checks that status before packaging. Verify the
   retained ZIP's checksum against the sidecar and JSON and its attestation
   against the source repository, platform-check workflow, and candidate
   source SHA. In the verified JSON, match both the provenance invocation ID
   and certificate run invocation URI to the selected run and attempt before
   using the ZIP for local-manifest install and upgrade. Preserve the run ID,
   attempt and final ZIP SHA-256 from the approved installation evidence.
   The package job verifies the ZIP. Record sign-in startup and manual Task
   pickup separately in the
   [interactive Windows walkthrough](architecture/agent-and-shell-integration.md#try-the-installed-windows-worker).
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

After publication, download the archive and checksum from the exact numbered
RC into a new directory. Follow [release asset verification](release.md#release-assets)
with the RC tag. Match the attestation to the approved candidate commit and,
on Windows, the approved platform-check artifact. Extract separately from
Homebrew-managed files. Run the extracted executable's `--version` by
absolute path and record the exact RC version, hashes, and provenance.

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
Use a clean macOS installation for the new-user check and the installed
Windows candidate for the interactive check. Record their outcomes in the
candidate record.
Functional changes require another RC. Prepare a stable version/lock/notes commit,
review its diff against the accepted RC, repeat the pre-tag exact-SHA checks above,
then obtain stable publication approval. Rebuild stable artifacts; never relabel
RC binaries or change an RC Release into a stable Release. Run fresh version,
readiness and Worker smoke checks on the stable artifacts.

Follow the [cutover guide](operations/upgrade-v0-0-3.md) for matching builds,
fresh Ledger, uncertain commands, backups, and rollback. Record the
candidate's schema generation, activated Events, and matching configuration
and toolchain. Keep tokens out of release evidence.

For RC-to-final, declare Ledger reuse for the exact candidate. Preserve data
only after the final readers replay RC-written Events on disposable SQLite
and PostgreSQL copies. Start the server, verify readiness, then start matching
Workers and CLI sessions. For RC-to-v0.0.2, preserve RC data separately and
use the preserved v0.0.2 Ledger, configuration, and binaries. If restoring
that Ledger from backup, confirm its cutoff and obtain acceptance of any
lost records first. Keep external work separate from database restoration.
See the [cutover guide](operations/upgrade-v0-0-3.md).
