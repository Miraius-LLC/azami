## ADDED Requirements

### Requirement: Guide a missing Member observation

When the CLI cannot find a verifiable pane and agent session in the
selected observation, it SHALL explain how to compare the Worker socket
with the intended Herdr session. A missing observation alone SHALL NOT
be reported as proof of a different Herdr session.

#### Scenario: Member observation is missing

- **WHEN** Member verification reports a missing observation
- **THEN** the localized diagnostic directs the user to compare the socket shown by `azami worker status` with the intended Herdr session
- **AND** it explains what to do if the sockets differ or match
