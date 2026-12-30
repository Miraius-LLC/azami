## ADDED Requirements

### Requirement: Apply explicit Codex configuration to the dedicated App Server

Azami SHALL pass explicit Codex configuration overrides to both the
dedicated App Server and the TUI for managed launches and resumes. It
SHALL preserve user override order and leave Codex configuration files
untouched.

#### Scenario: Resume with explicit configuration

- **WHEN** a user supplies Codex `-c` or `--config` overrides to a managed resume
- **THEN** the dedicated App Server and TUI SHALL receive the explicit overrides in order
- **AND** trailing positional text after the Codex argument separator SHALL remain positional
