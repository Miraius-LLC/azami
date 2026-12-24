## MODIFIED Requirements

### Requirement: Distinguish past deferral from current recovery

Terminal Team status SHALL show unresolved delivery issues, including deferred deliveries and undelivered cancellation notices, without displaying settled delivery history. It SHALL distinguish awaiting input confirmation from an unknown input outcome. Team status JSON SHALL retain its existing fields and visibility.

#### Scenario: A deferred attempt recovered

- **WHEN** one attempt has a recorded Receipt and another still needs confirmation or recovery
- **THEN** Team status shows the unresolved attempt and omits the recovered history from text
- **AND** authorized Team status JSON still contains the delivery evidence

#### Scenario: Historical recovery rows fill the first page

- **WHEN** confirmed rows would fill the recovery limit ahead of unresolved work
- **THEN** the existing status read places unresolved deliveries and stopped deliveries for open Tasks ahead of history before applying that limit
- **AND** the order within each group is preserved and a stopped delivery for an open Task remains visible

#### Scenario: The caller needs a Receipt

- **WHEN** Team status points to history or an unresolved Task closure points to a Receipt
- **THEN** the suggested commands select the same Team
- **AND** the Receipt command uses JSON
