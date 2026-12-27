# Tasks

## 1. Version preparation and guard

- [x] 1.1 Integrate identify-prerelease-builds first, then extend the publication validator to numbered RCs, retaining dev rejection and manifest/lock equality. Test stable/rc.1 positives, rc/rc.0/rc.01/dev/other suffix/build metadata negatives, missing lock entries and mismatches before every publishing side effect. Keep stable comparators/plugin baselines unchanged and verify their RC exclusion.
- [x] 1.2 Rehearse the pinned release resolver's RC preparation in a disposable repository; document a tested explicit preparation path if unsupported. Verify exact version/lock/tag contents, increasing candidate numbers, stable promotion diff and post-stable next-dev instructions without invoking real publication.

- [x] 1.3 Adapt platform/compatibility workflow revision selection to the committed candidate before any release tag. Test head-SHA mismatch, moved branch and called-job checkout mismatch rejection; require successful run evidence matching the release commit before tag creation, including stable preparation. Document branch dispatch and exact-SHA verification instead of origin/develop-only checks.

## 2. Channel isolation and recovery

- [x] 2.1 Extend the generated release workflow through the agreed reproducible source; assert RC plan/final manifests, prerelease and explicit not-latest flags, false publish-prereleases/force-latest and pre-host guard ordering after regeneration. Fixture-test stable and RC paths, including corrupted classification. Preserve no installer assets and both Homebrew stable-only gates.
- [x] 2.2 Exclude RC tags from image validation/publication jobs for push, dispatch and reusable calls. Preserve the existing stable image flow and test gates with local fixtures. Document local builds from the exact candidate commit; do not add registry writer-protection machinery.

- [x] 2.3 Document exact archive/checksum installation for both platforms, local image builds and stable-only Homebrew. Test representative fixtures and require checksum/version/provenance checks before replacement; do not invent a shell installer.
- [x] 2.4 Add partial-publication recovery instructions and fixture cases for existing releases, missing assets, conflicting digests, lost upload responses. Verify immutable-tag/asset policy and explicit partial outcome reporting; no blind gh release create rerun or asset clobber.

## 3. Candidate acceptance and compatibility

- [x] 3.1 Add a candidate release-record template with daily-use evidence from the maintainer, exact identities, platform and channel evidence, independent review, blockers and explicit stable approval. Verify unexecuted mandatory evidence blocks promotion and functional changes require another RC.
- [x] 3.2 Write version-labeled RC-to-final and RC-to-v0.0.2 procedures linked to server operations and the coordinated cutover. Apply ADR 0012, keep v0.0.2 rollback on its separate Ledger, and explicitly record the data-loss cutoff for a backup restore.
- [ ] 3.4 Before publication, rehearse the exact candidate with fresh disposable SQLite and PostgreSQL Ledgers, matching builds, configuration restoration, and unknown creation outcomes. Review the included storage changes. If reusing an RC Ledger is proposed, separately verify the exact final candidate against a disposable copy with RC-written Events before approving reuse. Never test on the live Ledger.
- [x] 3.3 Run focused verification and required workspace/OpenSpec checks, inspect final diff and record actual failures/skips. Review against the integrated identify-prerelease-builds guard; retain final-candidate storage evidence in task 3.4 before publication approval.

## Workflow follow-up

- Each actual RC tag, Release, workflow dispatch and stable promotion needs separate publication authorization. Record real public metadata and stable-channel invariants after the authorized publication; fixtures alone are not a production release claim.
- Rebuild stable artifacts after acceptance and perform version/readiness/Worker smoke verification before declaring the stable release complete.

Task 3.4 is an open acceptance gate for the exact release build. Track it in
the [v0.0.3 completion criteria](../../../../docs/roadmap/v0-0-3.md#completion-criteria)
after archiving this implementation change.
