## ADDED Requirements

### Requirement: Exclude manual and stock Codex targets from native Delivery

Azami SHALL exclude manual owned targets and independently launched Codex
from automatic Delivery, including retry and recovery. It SHALL issue
no new input permit and submit no provider or terminal input. It SHALL
accept no new Receipt for an unadmitted attempt. A valid late Receipt
for a previously admitted attempt SHALL reconcile only that original
Delivery. Eligible routes on the same Node SHALL retain their capabilities.

#### Scenario: Process Delivery on a mixed Node

- **WHEN** a coordinator creates work for manual, stock Codex and eligible automatic targets on one Node
- **THEN** Task creation remains available, ineligible offers defer without retaining capacity and eligible deliveries and valid Receipts continue

#### Scenario: Reject stale input or receipt evidence

- **WHEN** an ineligible target is offered again or an old hook report targets a current manual or stock Codex binding
- **THEN** no permit, input or Receipt is created for that target

#### Scenario: Reconcile a valid late Receipt after retirement

- **GIVEN** the original Ledger has a Delivery admitted before its target was retired
- **WHEN** a valid late Receipt matches the original admitted attempt
- **THEN** Azami records its outcome once under the existing verification rules
- **AND** neither the retired seat nor input authority is restored
