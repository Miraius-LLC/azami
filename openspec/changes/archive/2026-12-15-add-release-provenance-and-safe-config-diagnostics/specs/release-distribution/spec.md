## ADDED Requirements

### Requirement: Attest public release archives

The release workflow SHALL publish GitHub build provenance for both Azami
archives on public release tag builds. Pull request runs SHALL skip attestation.
The release guide SHALL show how to verify the expected repository, release
workflow, and version tag against a downloaded archive.

#### Scenario: Verify a public release archive

- **WHEN** the user downloads an archive from a versioned public release
- **THEN** the documented GitHub CLI command verifies its build provenance
  against the expected repository, workflow, and version tag

#### Scenario: Plan a release from a pull request

- **WHEN** a pull request triggers the release workflow
- **THEN** the workflow does not publish artifact attestations
