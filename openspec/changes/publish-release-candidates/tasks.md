# Tasks

## 1. Version preparation and guard

- [ ] 1.1 Coordinate with member-6 and integrate identify-prerelease-builds first; extend the publication validator to numbered RCs, retaining dev rejection and manifest/lock equality. Test stable/rc.1 positives, rc/rc.0/rc.01/dev/other suffix/build metadata negatives, missing lock entries and mismatches before every publishing side effect. Keep stable comparators/plugin baselines unchanged and verify their RC exclusion.
- [ ] 1.2 Rehearse the pinned release resolver's RC preparation in a disposable repository; document a tested explicit preparation path if unsupported. Verify exact version/lock/tag contents, increasing candidate numbers, stable promotion diff and post-stable next-dev instructions without invoking real publication.

- [ ] 1.3 Adapt platform/compatibility workflow revision selection to the committed candidate before any release tag. Test head-SHA mismatch, moved branch and called-job checkout mismatch rejection; require successful run evidence matching the release commit before tag creation, including stable preparation. Document branch dispatch and exact-SHA verification instead of origin/develop-only checks.

## 2. Channel isolation and recovery

- [ ] 2.1 Extend the generated release workflow through the agreed reproducible source; assert RC plan/final manifests, prerelease and explicit not-latest flags, false publish-prereleases/force-latest and pre-host guard ordering after regeneration. Fixture-test stable and RC paths, including corrupted classification. Preserve no installer assets and both Homebrew stable-only gates.
- [ ] 2.2 Restrict image validation/publication to stable or numbered RC with manifest/lock equality; preserve default-branch/manual/enable-variable/first-attempt/environment approval gates. Verify exact tag/digest output and absence of latest/floating tags with nonpublishing workflow fixtures. Document separate image availability and approval. Add serialized publish-entry tests: absent tag publishes, matching manifest digest/provenance returns the verified digest with zero pushes, different bytes (even same commit) reject and require next RC, registry/auth/timeout/ambiguous absence stops. Cover lost-response recovery and external-writer protection; compare registry manifests, not local image IDs.
- [ ] 2.3 Document exact archive/checksum installation for both platforms, optional pinned image installation and stable-only Homebrew. Test representative fixtures and require checksum/version/provenance checks before replacement; do not invent a shell installer.
- [ ] 2.4 Add partial-publication recovery instructions and fixture cases for existing releases, missing assets, conflicting digests, lost upload/push responses and failed image summary capture. Verify immutable-tag/asset policy and explicit partial outcome reporting; no blind gh release create rerun or asset clobber.

## 3. Candidate acceptance and compatibility

- [ ] 3.1 Add a candidate release-record template with daily-use evidence from Fujii, exact identities, platform and channel evidence, independent review, blockers and explicit stable approval. Verify unexecuted mandatory evidence blocks promotion and functional changes require another RC.
- [ ] 3.2 Write version-labeled RC-to-final and RC-to-0.0.2 procedures linked to server operations and rename cutover. Exercise representative SQLite/PostgreSQL copies, RC-written Events, unknown creations and configuration restoration; classify each supported rollback or backup-only recovery and explicitly record data-loss cutoff. Never test on the live Ledger.
- [ ] 3.3 Run focused verification and required workspace/OpenSpec checks, inspect final diff and record actual failures/skips. Review the plan against member-6's final guard implementation and the final set of candidate storage changes before enabling publication.

## Workflow follow-up

- Each actual RC tag, Release, workflow dispatch and stable promotion needs separate publication authorization. Record real public metadata and stable-channel invariants after the authorized publication; fixtures alone are not a production release claim.
- Rebuild stable artifacts after acceptance and perform version/readiness/Worker smoke verification before declaring the stable release complete.
