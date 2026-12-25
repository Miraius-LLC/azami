## ADDED Requirements

### Requirement: Defer manual owned targets before input admission

Azami SHALL defer automatic Delivery to manual owned targets before input
admission, including retry and recovery. It SHALL issue no new permit,
submit no input and accept no Receipt for an unadmitted attempt. Eligible
routes, including eligible stock Codex seats, SHALL remain available.

#### Scenario: Process Delivery on a mixed Node

- **WHEN** a coordinator creates work for manual and eligible automatic targets on one Node
- **THEN** Task creation remains available, manual offers defer without retaining capacity and eligible deliveries and valid Receipts continue

#### Scenario: Reject evidence for an unadmitted attempt

- **WHEN** a retry targets a manual binding or a hook reports input for an attempt that was never admitted
- **THEN** Azami grants no input permit and records no Receipt for that attempt

#### Scenario: Reconcile a valid late Receipt

- **GIVEN** the original Ledger admitted a Delivery before the target lost its authority
- **WHEN** a valid late Receipt matches the original admitted attempt
- **THEN** Azami records its outcome once under the existing verification rules
- **AND** the Receipt grants no live seat or new input authority
