## ADDED Requirements

### Requirement: Isolate numbered release candidates

Numbered RCs SHALL use MAJOR.MINOR.PATCH-rc.N with positive N and no leading zeros. They SHALL be immutable GitHub prereleases, never latest. Stable Homebrew and default installation channels SHALL remain unchanged. RC installation SHALL require an explicit version; no shell installer or RC tap SHALL be added.

#### Scenario: Publish an opted-in candidate

- **WHEN** an approved numbered RC is published
- **THEN** both supported platform archives, checksums and provenance identify that exact candidate
- **AND** GitHub marks it prerelease and not latest, the stable tap is unchanged, and no shell installer is produced
- **AND** an optional separately approved image is published only under its exact tag and digest, without floating tags

### Requirement: Promote only verified candidates

Stable promotion SHALL require recorded daily-use evidence from Fujii on develop and the numbered RC, review and required verification, channel isolation and explicit stable approval. Stable artifacts SHALL be rebuilt with the stable version rather than relabeling candidate artifacts.

#### Scenario: Candidate has missing evidence

- **WHEN** required compatibility, platform, daily-use or channel-isolation evidence is missing or a release-blocking defect remains
- **THEN** promotion stops and the candidate record identifies the missing or failed checks

#### Scenario: Accept a candidate

- **WHEN** acceptance passes and stable publication is approved
- **THEN** the stable commit's difference from the accepted RC is reviewed and stable artifacts receive new smoke verification
- **AND** functional changes require another candidate rather than bypassing candidate acceptance

### Requirement: State candidate rollback limits

Every candidate SHALL document its Ledger and configuration upgrade/rollback policy, including RC-to-final and RC-to-0.0.2. An in-place downgrade SHALL be advertised only with target-specific reader evidence. Unsupported or unknown compatibility SHALL require a verified pre-upgrade backup and disclose loss of post-backup records.

#### Scenario: Old reader cannot read candidate data

- **WHEN** the candidate activates an unsupported Event version or raises the compatibility floor
- **THEN** instructions refuse direct downgrade, preserve candidate data and require verified backup restoration before starting the old server
- **AND** they restore matching configuration and toolchain, resolve uncertain writes before switching, and warn that restoration does not merge new records or undo external work

### Requirement: Recover partial publication without replacing public artifacts

Recovery SHALL inspect existing tags, release metadata, asset digests and image references before retrying. Published candidate identities and bytes SHALL remain immutable. Changed or corrupt candidates SHALL be superseded by another numbered RC; recovery SHALL report partial channel outcomes accurately.

#### Scenario: Publication response is lost

- **WHEN** upload or registry push has an uncertain outcome
- **THEN** recovery checks the exact public identity and provenance before resuming only verified missing steps
- **AND** it does not overwrite conflicting artifacts, move the tag or repeat an unapproved image publication

### Requirement: Verify the committed candidate before tagging

Candidate publication SHALL require successful platform and compatibility workflow evidence for the exact committed release preparation before a release tag is created. Workflow head SHA and actual checkout revisions SHALL match the intended release commit.

#### Scenario: Checks tested another revision

- **WHEN** a workflow tests origin/develop, a moved branch or a called-job revision different from the release commit
- **THEN** tag creation remains blocked until successful matching evidence is available

### Requirement: Preserve existing image tag contents

Image publication SHALL verify the exact tag before pushing. A verified matching manifest digest and provenance SHALL return that digest without a push. Different bytes SHALL be rejected with next-RC guidance. Unknown registry state SHALL stop publication. This contract SHALL apply to every approved retry and dispatch.

#### Scenario: Repeat publication of an existing image

- **WHEN** the existing tag matches the approved checked artifact's registry digest and provenance
- **THEN** publication succeeds by returning that verified digest and performs no push

#### Scenario: Existing image differs or cannot be verified

- **WHEN** the tag contains different bytes, or registry state or provenance cannot be verified
- **THEN** publication stops without replacing the tag
- **AND** differing bytes require another RC; unknown state requires investigation rather than an assumption of absence

#### Scenario: Concurrent publisher

- **WHEN** publication could race another authorized publisher
- **THEN** writers are serialized and destination state is rechecked before a write
- **AND** uncontrolled external writers block publication until the tag can be protected
