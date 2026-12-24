## ADDED Requirements

### Requirement: Reconcile Codex pickup for the original Task Delivery

For an admitted Codex Task, the Worker SHALL use exact native pickup or
hook evidence to settle the original Delivery. Queue acceptance establishes
queueing. A matching turn-start hook establishes agent start. Reconciliation
SHALL preserve the original admission and avoid issuing a second input.

#### Scenario: A Codex Task starts before the submission result is settled

- **WHEN** the queue call returns or loses its reply and matching pickup evidence identifies the original admitted Task and native conversation
- **THEN** the Worker records the corresponding existing Receipt and later Team reads show the confirmed stage
- **AND** only the original input is sent

#### Scenario: The exact evidence is missing

- **WHEN** the queue accepted input but no exact pickup evidence is available, or the only evidence belongs to another Delivery or conversation
- **THEN** the Worker does not infer a Receipt or issue a second input
- **AND** the Delivery remains unconfirmed until matching evidence arrives
