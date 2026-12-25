# Spec Delta

## Purpose

Preserve routing for verified Codex receipt hooks across repeated local installation.

## ADDED Requirements

### Requirement: Reuse verified generated hook routing

Repeated hook installation SHALL reuse saved routing only when independent
ownership evidence matches the complete installed entry and settings location.
It SHALL preserve edited, duplicate or ambiguous entries and report a
conflict before publishing either provider settings file.

#### Scenario: Verified route in a different environment
- **WHEN** independent evidence matches the installed entry and the current environment would derive a different receipt route
- **THEN** install retains the verified socket and Codex home while converging the executable
- **AND** matching settings bytes are not rewritten

#### Scenario: No ownership evidence for an existing entry
- **WHEN** no independent ownership record exists
- **THEN** the Stage 1 checks still govern whether the entry is eligible for install
- **AND** an ownership marker or binary digest alone does not authorize adoption

### Requirement: Reconcile interrupted publication safely

Ownership and settings publication SHALL be recoverable from their recorded
before and after identities. Recovery SHALL preserve user edits and report
uncertain state without adopting ambiguous entries.

#### Scenario: Installer exits between writes
- **WHEN** an interrupted publication leaves one provider file or the ownership record at an earlier state
- **THEN** install resumes only a recorded transition with matching evidence for every affected file
- **AND** unexpected content produces a conflict without overwriting either provider file
