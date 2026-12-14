# Design

## Context

See proposal.md. Read-only survey at repository commit
48ccc5b7163c6fc1133d7cb26eb4a964d37b7ea1, plus the uncommitted
build-identity worktree on 2026-12-14. Workflow execution, publishing and
runtime compatibility trials were not performed. Source inspection predicts
behavior; it does not certify a deployed release or current registry contents.

## Goals / Non-Goals

Provide an explicit candidate checkpoint with stable-channel isolation and
honest recovery instructions. Do not add an updater, RC tap, shell installer,
new storage contracts, automatic promotion, or mixed-version operation.
Dev display/logging and dev publication rejection stay owned by
identify-prerelease-builds. This change enables only the numbered RC exception.

## Decisions

### Version and progression

Use `0.0.3-dev` for daily development, `0.0.3-rc.1`, `0.0.3-rc.2`, ... for
immutable candidates and `0.0.3` for stable; tags add `v`. RC numbers start at
1, have no leading zero and increase; bare `-rc`, other prerelease labels and
build-metadata variants are not publication inputs. Do not compare dev and RC
by lexical order: progression is explicit policy, not an updater algorithm.

1. Exercise develop daily and record actual commit/source state and outcomes.
2. Freeze a reviewed candidate commit, set all workspace manifest/lock versions
   to the numbered RC, prepare its release record and validate without publishing.
   Keep subsequent development separate; never move a published candidate tag.
3. After separate approval, publish the RC and let opt-in testers verify the
   downloaded artifacts. Fixes require the next RC and renewed affected evidence.
4. Once acceptance below passes, make a stable version/lock/notes commit from
   the accepted candidate. Review its exact diff: only release identity/notes
   changes may bypass another RC. Rebuild and verify stable artifacts; do not
   rename RC binaries or flip the existing prerelease into stable.
5. After stable publication succeeds, move develop to the next planned `-dev`
   (normally `0.0.4-dev`), owned by identify-prerelease-builds. Do not publish it.

The external release helper behind `.config/develop-tools/resolve` is not
implemented in this repository. Do not claim its RC bump/tag flow works:
implementation must rehearse the pinned helper in a disposable repository or
provide a documented explicit version-preparation path. No helper/tag command
is executed by this proposal.

### Publication paths: observed versus required

| Path and evidence | Current matching RC-tag behavior | Required candidate behavior |
| --- | --- | --- |
| Cargo.toml:57-69; release.yml:45-88 | dist 0.33.0; broad tag filter accepts RC; plan uses host create on tag pushes | Mandatory guard before any host create accepts only stable or numbered RC with exact committed manifest/lock equality; keep dev rejected |
| release.yml:279-291 | manifest announcement_is_prerelease supplies gh --prerelease; no explicit --latest=false | Assert plan and final manifest agree with RC classification; create as prerelease and explicitly not latest; assert public metadata afterward |
| release.yml:293-305; homebrew-bump.yml stable-tag step | custom publish skips prerelease by default; inner stable regex and plan check reject RC even if called | Retain both guards, publish-prereleases=false and force-latest=false; no RC formula or tap mutation |
| Cargo.toml:62; release-distribution spec | installers=[]; no Azami shell installer exists. release.yml curl installer installs dist itself | Preserve no shell assets. Do not document a fictional Azami curl installer; stable users get no new installer channel |
| server-image-check.yml:9-47 | RC matches push glob and validation regex; tag must equal Cargo version; local amd64 build/smoke, no push | Limit accepted publication versions to stable/numbered RC; verify lock equality and candidate version metadata; check is not publication approval |
| server-image-publish.yml:3-90 | Manual default-branch dispatch only; publish input, enable variable, first attempt and environment approval required; pushes exact tag only | Add fail-closed existing-tag digest/provenance check (matching=no-op, different=next RC, unknown=stop); preserve approval gates; RC reference v0.0.3-rc.N plus digest only; never latest, floating rc, major or minor tags |
| build-identity release.yml:63-68 (member-6) | New pre-host require-release-version guard accepts stable only and rejects RC | Extend its classification, do not remove/bypass/move guard; coordinate generated-workflow source and regeneration assertions |

Primary sources inspected (in addition to repository source):

- [dist 0.33.0 release template](https://github.com/axodotdev/cargo-dist/blob/v0.33.0/cargo-dist/templates/ci/github/release.yml.j2): generated release ordering and prerelease flags.
- [dist configuration](https://axodotdev.github.io/cargo-dist/book/reference/config.html#publish-prereleases): publisher opt-in defaults false; force-latest overrides prerelease handling and must remain false.
- [GitHub latest release API](https://docs.github.com/en/rest/releases/releases#get-the-latest-release): excludes drafts and prereleases.
- [gh release create](https://cli.github.com/manual/gh_release_create): explicit prerelease and latest controls.
- [dist shell installer](https://axodotdev.github.io/cargo-dist/book/installers/shell.html): generated script downloads an artifact URL; it is not enabled in Azami.

Do not confuse action tag globs with semver validation. Existing image regex
also accepts dev-like suffixes; harden the publication path and its called
checker without weakening the daily-build guard. PR planning remains nonpublishing.
Keep stable-only `compare-release-tags` and plugin baseline selection separate
from the new stable-or-RC tag validator (`xtask/src/release_version.rs:94,131,140`).

### Explicit installation

Offer the two existing platform archives with checksums and attestations from
`releases/download/v0.0.3-rc.1/`, never a floating latest URL. For example,
after publication, the macOS tester downloads
`azami-aarch64-apple-darwin.tar.xz` and its `.sha256` from that exact tag,
checks `shasum -a 256 -c azami-aarch64-apple-darwin.tar.xz.sha256`, extracts
into a new candidate directory, and invokes that binary by absolute path.
Linux uses `azami-x86_64-unknown-linux-gnu.tar.xz` and `sha256sum -c`.
Follow [direct installation](../../../docs/release.md) for archive layout;
record `--version` and commit provenance before any replacement.
Do not overwrite Homebrew-managed files. `brew upgrade` remains stable-only.
For an approved published image, select the exact RC tag and recorded digest
using [container operations](../../../docs/operations/server.md#replace-a-container-or-switch-to-a-published-image).
No RC image is implied to exist until its separately approved push succeeds.

### Maintainer walkthrough (future procedure, not executed)

This walkthrough applies after this proposal is implemented and its checks pass.
Replace bracketed values before running commands. Use the explicit preparation
path until the external release helper's RC support is verified.

1. In the reviewed release checkout, inspect `git status --short` and
   `git rev-parse HEAD`. Stop for unrelated edits. Record Fujii's daily-use
   evidence in `docs/release/v-0-0-3-rc-1.md` (chosen record name); inspect
   `git diff` against the tested develop commit.
2. Edit workspace.package.version in Cargo.toml to `0.0.3-rc.1`; regenerate
   Cargo.lock with `cargo generate-lockfile --offline`. Review the diff and
   reject unrelated dependency changes; all workspace package versions must
   match. Prepare candidate notes and the compatibility record, then commit
   the reviewed preparation through the normal contribution workflow (only
   when separately authorized). The candidate commit must exist before its
   platform checks; a check of origin/develop is not candidate evidence.
3. On that committed preparation, run `mise run check` and the following
   nonpublishing checks. Make the exact commit available on an authorized
   candidate branch, without creating or pushing a release tag. Dispatch the
   platform/compatibility workflow against that branch. Record its run URL,
   successful conclusion and head SHA; require head SHA = release_commit and
   evidence that every called job actually checks out that SHA. The current
   referenced origin/develop procedure is insufficient: adapt the checker to
   accept/propagate the candidate revision before enabling this release flow.
   If a branch moves or any job tests another revision, stop and rerun against
   the intended commit. Verify this evidence before step 4, never first after
   pushing the release tag. On the committed preparation, run:

   ```sh
   release_commit=$(git rev-parse HEAD)
   mise exec -- cargo run --locked -p xtask -- require-release-version v0.0.3-rc.1 "$release_commit"
   mise exec -- dist plan --tag=v0.0.3-rc.1 --output-format=json
   ```

   Confirm the exact tag, both archives, announcement_is_prerelease=true,
   publish_prereleases=false, and no shell installers. Stop on failure; a
   stock pre-RC guard rejects this tag and must not be bypassed.
4. After explicit publication approval, prepare reviewed annotation text in
   a file and create an annotated tag on that exact commit:

   ```sh
   git tag -a v0.0.3-rc.1 "$release_commit" -F '[REVIEWED NOTES FILE]'
   git show --no-patch v0.0.3-rc.1
   git push origin refs/tags/v0.0.3-rc.1
   ```

   In GitHub Actions, inspect **Release** and **Check server image** for that
   tag. In Releases, verify the candidate's prerelease flag and complete
   archives/checksums/attestations; verify the existing stable latest and tap
   remain unchanged. Do not assume a green image check published an image.
5. If an RC image is wanted, follow [the separate image procedure](#optional-image-publication) below.
6. Install the exact archive or approved image as described above, perform
   the coordinated backup/replacement procedure below, and exercise daily
   work on the RC. Record version/commit, dates, results and unresolved issues.
   Use the next RC number for fixes and repeat affected checks.
7. When Fujii accepts the complete evidence, change manifests/lock and notes
   to `0.0.3`, commit the reviewed preparation, then repeat step 3 with
   `v0.0.3` (prerelease=false). After explicit stable approval, repeat the
   annotated-tag/push flow for `v0.0.3`. Inspect Release and Homebrew update,
   verify public assets and fresh installation/upgrade, and optionally publish
   the stable image with its own approval. Do not change the RC release flags.
8. Upgrade RC installations with the final artifacts using the coordinated
   procedure. Once stable publication is complete, prepare the next develop
   version `0.0.4-dev` with matching lock entries and normal review; no tag.
   If any step fails, use the recovery table rather than advancing the version.

### Optional image publication

After the candidate tag exists, open **Publish server image → Run workflow**
on the default branch, enter `v0.0.3-rc.1` and leave publish false for a
check-only run. For a separately authorized push, use a fresh dispatch with
publish true and approve the server-image-publish environment prompt. Missing
enablement or approval means unavailable, not permission to bypass a gate.
Record the returned registry digest and confirm no latest tag was written.

The current workflow pushes the tag unconditionally; a fresh approved dispatch
can replace its contents. Approval and first-attempt checks do not prevent this.
Add a fail-closed check at the publish entry, under the existing serialized
publication concurrency, before any push:

- If the exact tag is provably absent, publish the verified artifact and record
  its registry manifest digest and provenance.
- If it exists, verify its manifest digest and artifact provenance against the
  approved checked artifact (including commit, version and platform). If they
  match, return the verified existing digest and succeed without any push.
- If bytes differ, reject with next-RC guidance. The same source commit alone
  is not sufficient: rebuilds can produce different bytes.
- Authentication failures, timeouts, malformed registry responses, missing
  provenance or an ambiguous absence result stop publication. Never interpret
  these as an absent tag. Compare registry manifest digests, not Docker image IDs.

Retain checked artifact/digest evidence so a lost push response can be reconciled.
Recheck immediately before the write; all authorized publishers must use this
serialized entry. If another writer can mutate the tag outside this boundary,
stop until access is restricted or registry immutability is enforced; a simple
check-then-push does not provide atomic protection against external writers.
On rerun, existing verified bytes are a no-op; conflicting bytes require the next
RC even with a new approval. Document this in the workflow's own entry contract.

### Ledger and configuration transitions

A version suffix is not a compatibility promise. Candidate records must name
schema generation, activated Event versions, configuration/Formation changes,
and tested rollback targets. `packages/storage/src/compatibility.rs:235-270`
checks generation and known migration history; accepting additive migrations
alone is insufficient. `packages/storage/src/ledger/event_registry.rs:303-337`
rejects readers lacking activated Event support. Never lower floors, delete
registry entries or rewrite historical Events to force a downgrade.

| Transition | Ledger | Configuration and commands |
| --- | --- | --- |
| RC to final from the accepted candidate | Expected same storage contract; prove replay of RC-written data on SQLite/PostgreSQL before saying so; release-only version bump introduces no migration | Preserve protected configuration and Worker enrollment; version-label any final changes; replace server/Workers/CLI together |
| RC to 0.0.2 with verified compatible schema and Event set | In-place return is allowed only by candidate-specific old-binary evidence; retain original IDs | Restore 0.0.2 commands, launchers, Formation files and saved old configuration; Task rename is a CLI/file break, not automatic backward translation |
| RC to 0.0.2 with new unsupported Events, raised floor, or unknown compatibility | In-place downgrade unsupported. Restore a tested pre-RC backup into a separate recovery target; preserve RC data separately | Restore matching old config/credentials and binaries. All post-backup records are absent from restored state; no automatic merge/replay |

No unconditional RC-to-0.0.2 rollback is promised. For example, future additive
Role Events from seated-run-commands cannot be assumed readable by 0.0.2.
The rename proposal preserves old storage names, but new `task:` creations
cannot safely be retried under the old ID factory. Resolve uncertain Run start
and Task creation outcomes with the originating toolchain before either upgrade
or rollback. Empty reports are not proof of failed creation; do not mint a new
command ID. See [rename cutover](../rename-assignment-to-task/design.md).

Operational sequence: stage verified artifacts; pause agent commands; resolve
uncertain writes; stop Workers, then server; take a consistent database backup
and protected snapshots of config/launchers/Formation files and Worker state.
Do not copy a live SQLite main file without its consistency procedure. Follow
[server migration/replacement](../../../docs/operations/server.md) for SQLite
or PostgreSQL backup/restore. Apply only documented migration; start server,
check readiness, start matching Workers, verify observations and existing
Task/report identities, then resume CLI sessions. On rollback, stop new writers
first and keep their data; restore only after explicit acceptance of the backup
cutoff's data loss. Reconcile external completed work separately to avoid doing
it twice. Never include secrets in public release evidence.

### Stable promotion acceptance

Require Fujii's recorded daily-use confirmation on develop and the actual
numbered RC, with dates, commit/artifact hashes, platform and observed outcomes.
No arbitrary elapsed-time threshold substitutes for evidence. Cover assigning,
receiving, progress/result, reviewing/closing Tasks, identity recovery and
server/Worker restart recovery with real normal work. Record failures and fixes.
Require independent review, focused/workspace/platform checks appropriate to
included changes, both platform archive smoke checks, SQLite/PostgreSQL
upgrade and advertised rollback exercises, checksum/attestation checks,
channel isolation (prerelease flag, stable latest unchanged, tap unchanged,
no installer, no image latest), and resolved release-blocking defects.
Unexecuted mandatory evidence blocks promotion. Fujii explicitly approves
stable after reading the candidate record. Stable artifacts get fresh version,
readiness and Worker smoke checks because their build identity changed.

### Partial-publication recovery

| Failure point | Recovery rule |
| --- | --- |
| Guard/plan/build before public assets | Fix source and use next RC if candidate content changes; retry only same immutable commit/inputs for transient failures |
| Release exists or some assets uploaded | Inspect tag commit, prerelease/latest flags, complete asset names/digests and run records before retry. Existing gh release create is not idempotent. Complete only verified missing steps from retained matching artifacts; never overwrite public bytes with a rebuild under the same tag |
| Wrong metadata or corrupt/public candidate | Stop promotion, mark candidate withdrawn with reason, leave audit history, publish corrected next RC. Restore stable channel pointers if accidentally changed only after verifying prior values |
| Image pushed but digest capture failed | Apply the publish-entry existing-tag check: return the verified matching digest without pushing; stop on unknown state or conflicting bytes. Conflicting bytes require next RC. Existing first-attempt gate requires a new approved dispatch, not rerun of publish job |
| Homebrew or stable publication later fails | RC never invokes tap updates. Stable recovery follows release guide's verified asset/formula procedure; do not silently declare all channels complete |

An absent API response does not prove nothing was published. Keep immutable
public tags and asset checksums; record completed/skipped/failed channels and
resume only the verified missing operation after authorization. Do not delete
and recreate a published candidate as a shortcut.

## Risks / Trade-offs

- Archive-only RC is less convenient than an RC tap, but avoids another mutable channel.
- Daily builds may contain new Events: require release-specific compatibility evidence, not the rename-only promise.
- Generated workflow edits can be lost: extend member-6's regeneration approach and test guard ordering and RC flags after generation.
- External helper behavior and live release/registry settings remain unverified: fixture/rehearsal tasks block enabling publication until proven.

## Migration Plan

Land after identify-prerelease-builds. Coordinate release.yml, xtask guard tests
and docs/release.md with member-6; read that worktree again before implementation
because this survey is a snapshot. Preserve existing stable publication and
Homebrew archive contracts (including pending publish-homebrew-release-archives).
No runtime code or distribution setting is changed by this proposal.
