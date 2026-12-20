## ADDED Requirements

### Requirement: Exclude manual and retired stock targets from native Delivery

Azami SHALL exclude manual owned targets from automatic Delivery,
including retry and recovery. Preserve eligible stock Delivery through
Stages A and B. After both stages and the approved coordinator workflow
qualify, exclude stock targets only for roles approved for retirement.
For excluded targets, issue no new permit, submit no input and accept
no Receipt for an unadmitted attempt. Eligible routes, including an
approved stock coordinator route, SHALL retain their capabilities.

#### Scenario: Process Delivery on a mixed Node

- **WHEN** a coordinator creates work for manual, stock Codex and eligible automatic targets on one Node
- **THEN** Task creation remains available, ineligible offers defer without retaining capacity and eligible deliveries and valid Receipts continue

#### Scenario: Reject stale input or receipt evidence

- **WHEN** an ineligible target is offered again or an old hook report targets a manual binding or a stock Codex binding for a retired role
- **THEN** no permit, input or Receipt is created for that target

#### Scenario: Reconcile a valid late Receipt after retirement

- **GIVEN** the original Ledger has a Delivery admitted before its target was retired
- **WHEN** a valid late Receipt matches the original admitted attempt
- **THEN** Azami records its outcome once under the existing verification rules
- **AND** neither the retired seat nor input authority is restored
