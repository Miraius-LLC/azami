## MODIFIED Requirements

### Requirement: Distinguish pre-write deadlines after admission

After admission, the Worker SHALL report definitive non-submission with
the deadline reason if pre-write session observation or Claude socket
preparation exhausts the deadline. The report SHALL identify the
original input admission.

#### Scenario: The deadline expires before the macOS socket can receive input

- **WHEN** socket connection, write readiness, or the final socket observation expires before any input can be sent
- **THEN** the Worker reports the existing deadline non-submission reason for the original admission

#### Scenario: Session reobservation or Linux socket preparation expires

- **WHEN** session reobservation, Linux socket connection, or final Linux socket observation expires before any input can be sent
- **THEN** the Worker reports the existing deadline non-submission reason for the original admission

#### Scenario: An operation fails before the deadline

- **WHEN** connection fails or observation is unavailable before the deadline
- **THEN** the Worker reports unavailability for the original admission

#### Scenario: The deadline expires after partial socket input

- **WHEN** the deadline expires after the Worker may have sent some input
- **THEN** the Worker leaves the outcome uncertain and reconciles the original attempt without sending again
