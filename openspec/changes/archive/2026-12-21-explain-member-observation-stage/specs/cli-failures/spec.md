## ADDED Requirements

### Requirement: Identify the stage of a temporary Member observation refusal

When a command reports `member_observation_unavailable` from a known
observation stage, the CLI SHALL identify the stage in the terminal
message and in JSON `diagnostic.observation_stage`. The values SHALL be
`local_herdr`, `server_prepare`, or `server_execute`. The report SHALL
preserve the existing classification, retry safety, and next commands.
The CLI SHALL omit this field if it cannot establish a stage.

#### Scenario: Distinguish local and Server observation refusals

- **WHEN** a local Herdr read fails or the Server gives an explicit
  observation refusal during Prepare or Execute
- **THEN** text and JSON identify the failing stage
- **AND** the CLI preserves the original refusal and invocation deadline
- **AND** neither output includes a pane identifier, session identifier, or credential
