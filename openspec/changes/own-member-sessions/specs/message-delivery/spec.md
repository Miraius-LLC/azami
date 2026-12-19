## ADDED Requirements

### Requirement: Exclude manual and stock Codex targets from native Delivery

Azami SHALL exclude manual owned targets and independently launched Codex
from automatic Delivery, including retry and recovery. It SHALL issue
no input permit, submit no provider input or terminal input, and accept
no Receipt for such an attempt. Eligible routes on the same Node SHALL
retain their capabilities.

#### Scenario: Process Delivery on a mixed Node

- **WHEN** a coordinator creates work for manual, stock Codex and eligible automatic targets on one Node
- **THEN** Task creation remains available, ineligible offers defer without retaining capacity and eligible deliveries and valid Receipts continue

#### Scenario: Reject stale input or receipt evidence

- **WHEN** an ineligible target is offered again or an old hook report targets a current manual or stock Codex binding
- **THEN** no permit, input or Receipt is created for that target
