## ADDED Requirements

### Requirement: Codex delivery checks its thread store

The Worker SHALL verify the exact pane thread through its selected Codex executable before requesting input admission. A missing thread SHALL be reported as a delivery deferral, with guidance to check that the pane and the Worker use the same Codex store. The authorized Member overview SHALL show that reason for the affected seat while the deferral applies.

#### Scenario: The selected executable cannot see the pane thread

- **WHEN** the Codex executable reports that the pane thread is absent
- **THEN** the Worker defers delivery without requesting input admission or running the queue command
- **AND** the delivery and Member observation show the store diagnostic

#### Scenario: The queue child fails after admission

- **WHEN** the Worker's Codex queue child exits unsuccessfully or exceeds the delivery deadline
- **THEN** the Worker records the observed exit status or timeout and a fixed diagnostic category
- **AND** it preserves the uncertain outcome without recording the input body or raw child stderr
