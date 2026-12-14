## ADDED Requirements

### Requirement: Validate publication before release creation

The release workflow SHALL require validation before any release-creation step. Publishing SHALL reject development versions, unsupported tags, tag/workspace disagreement, missing or mismatched workspace lock entries, and unreadable version data. Every publishing path SHALL depend on successful validation. Stage 1 SHALL accept only stable release tags; RC publication is deferred.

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

#### Scenario: Stage 1 candidate tag
- **WHEN** an RC tag reaches the Stage 1 publishing workflow
- **THEN** validation rejects the unsupported channel before release creation

#### Scenario: Nonpublishing development plan
- **WHEN** a pull request plans artifacts from a development checkout without publishing
- **THEN** local planning remains possible without granting permission to create a Release

#### Scenario: Stable publication
- **WHEN** a stable tag exactly matches the workspace and all workspace lock entries
- **THEN** validation permits the existing publishing workflow to continue
