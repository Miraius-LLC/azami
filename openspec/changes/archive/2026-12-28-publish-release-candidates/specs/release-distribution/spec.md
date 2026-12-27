## ADDED Requirements

### Requirement: Isolate numbered release candidates

Numbered RCs SHALL use MAJOR.MINOR.PATCH-rc.N with positive N and no leading zeros. They SHALL be immutable GitHub prereleases, never latest. Stable Homebrew and default installation channels SHALL remain unchanged. RC installation SHALL require an explicit version; no shell installer or RC tap SHALL be added.

#### Scenario: Publish an opted-in candidate

- **WHEN** an approved numbered RC is published
- **THEN** both supported platform archives, checksums and provenance identify that exact candidate
- **AND** GitHub marks it prerelease and not latest, the stable tap is unchanged, and no shell installer is produced
- **AND** image workflows do not build or publish the RC; local builds remain possible

### Requirement: Promote only verified candidates

Stable promotion SHALL require a maintainer’s record of routine use and its outcomes on both the tested `develop` revision and the exact numbered RC, review and required verification, channel isolation and explicit stable approval. Stable artifacts SHALL be rebuilt with the stable version rather than relabeling candidate artifacts.

#### Scenario: Candidate has missing evidence

- **WHEN** required compatibility, platform, routine-use or channel-isolation evidence is missing or a release-blocking defect remains
- **THEN** promotion stops and the candidate record identifies the missing or failed checks

#### Scenario: Accept a candidate

- **WHEN** acceptance passes and stable publication is approved
- **THEN** the stable commit's difference from the accepted RC is reviewed and stable artifacts receive new smoke verification
- **AND** functional changes require another candidate rather than bypassing candidate acceptance

### Requirement: State candidate rollback limits

Every candidate SHALL document its Ledger and configuration cutover and rollback policy. A return to v0.0.2 SHALL use a separate Ledger and matching deployment. When restoration is required, instructions SHALL verify the backup and disclose the cutoff.

#### Scenario: Prepare a v0.0.3 candidate or final release

- **WHEN** preparing an initial v0.0.3 candidate under [ADR 0013](../../../../../../docs/adr/0013-fresh-ledger-release-cutover.md)
- **THEN** the instructions require a fresh Ledger and matching builds
- **AND** any RC-to-final reuse requires reader evidence for the exact final candidate

#### Scenario: Return from a candidate to v0.0.2

- **WHEN** the Operator returns from a v0.0.3 candidate to v0.0.2
- **THEN** instructions preserve candidate data separately and start the old server only with the preserved v0.0.2 Ledger or its verified restore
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

### Requirement: Exclude candidates from image workflows

RC tags SHALL NOT run image validation or publication jobs. Stable image behavior
SHALL remain unchanged. RC users MAY build locally from the exact commit; no
published RC image SHALL be advertised.

#### Scenario: Candidate selects an image workflow

- **WHEN** an RC tag is pushed or selected through dispatch or a reusable call
- **THEN** image validation and publication jobs are skipped before build or push
