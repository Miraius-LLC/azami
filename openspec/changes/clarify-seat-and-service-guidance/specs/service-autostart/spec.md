## ADDED Requirements

### Requirement: Explain how to recover from an unsafe systemd configuration ancestor

When a systemd Worker service operation refuses an unsafe configuration
directory ancestor, the CLI SHALL identify the ancestor and give guidance
for both existing registrations and new installations in the selected
language.

#### Scenario: The configuration directory ancestor is unsafe

- **WHEN** an unsafe ancestor prevents a Worker service operation
- **THEN** the diagnostic directs users with a registered unit to ask the administrator to check the existing path
- **AND** it directs users who have yet to register a unit to choose a trusted absolute XDG_CONFIG_HOME directory they own
