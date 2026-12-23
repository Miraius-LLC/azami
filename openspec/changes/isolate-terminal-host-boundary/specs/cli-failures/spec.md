## MODIFIED Requirements

### Requirement: Identify the stage of a temporary Member observation refusal

When a command reports `member_observation_unavailable` from a known
observation stage, the CLI SHALL identify the stage in the terminal
message and JSON `diagnostic.observation_stage`. The values SHALL be
`local_observation`, `server_prepare` or `server_execute`. The CLI
SHALL preserve classification, retry safety and next commands and
omit the field if the stage is unknown.

#### Scenario: Distinguish local and Server observation refusals

- **WHEN** local observation fails or the Server gives an explicit observation refusal during Prepare or Execute
- **THEN** text and JSON identify the failing stage using neutral terminology
- **AND** the original refusal and deadline are preserved
- **AND** neither output includes a target ID, session ID or credential
