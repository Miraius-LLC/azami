## ADDED Requirements

### Requirement: Guide a Member after a Result seat binding refusal

When a seated Member's Result write is refused with `seat_binding_changed`, the CLI SHALL explain that the seat used for the request could no longer be verified. The failure SHALL retain its classification and `retry_safe: false`. It SHALL offer the Team and Task's Report history as its next command and tell the Member which Report ID to look for across the available pages.

#### Scenario: Resubmit an unrecorded Result

- **WHEN** the Member confirms that the Report is absent from the complete history
- **THEN** the diagnostic's resubmission command uses the original Team, Task, kind, and Command ID, and the diagnostic instructs the Member to supply the original Report body on standard input

#### Scenario: History cannot confirm the outcome

- **WHEN** the Member cannot confirm the outcome from history
- **THEN** the diagnostic directs the Member to ask the coordinator to check the original Command ID before resubmitting
