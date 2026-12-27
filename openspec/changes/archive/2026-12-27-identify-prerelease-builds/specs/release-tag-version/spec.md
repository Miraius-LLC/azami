## ADDED Requirements

### Requirement: Validate publication before release creation

The release workflow SHALL require validation before any release-creation step. Publishing SHALL reject development versions, unsupported tags, tag/workspace disagreement, missing or mismatched workspace lock entries, and unreadable version data. Every publishing path SHALL depend on successful validation. Publishing SHALL accept stable tags and supported numbered candidate tags only when all workspace versions match the tag.

#### Scenario: Development tag matches manifests
- **WHEN** a publishing run selects v0.0.3-dev with matching development manifests
- **THEN** validation fails before dist host creation or GitHub Release creation

#### Scenario: Stable tag points at development workspace
- **WHEN** v0.0.3 selects a workspace at 0.0.3-dev
- **THEN** validation fails before release creation

#### Scenario: Stable versions disagree
- **WHEN** a stable tag differs from the workspace version or any workspace lock entry is missing or differs
- **THEN** validation fails and no release-creation step runs

#### Scenario: Validation cannot read inputs
- **WHEN** required version files cannot be read or parsed
- **THEN** publication stops rather than skipping validation

#### Scenario: Numbered candidate tag
- **WHEN** a supported numbered candidate tag exactly matches the workspace and all workspace lock entries
- **THEN** validation permits the candidate workflow to continue
- **AND** it rejects a different candidate number or a mismatched workspace lock entry before publication

#### Scenario: Nonpublishing development plan
- **WHEN** a pull request plans artifacts from a development checkout without publishing
- **THEN** local planning remains possible without granting permission to create a Release

#### Scenario: Stable publication
- **WHEN** a stable tag exactly matches the workspace and all workspace lock entries
- **THEN** validation permits the existing publishing workflow to continue
