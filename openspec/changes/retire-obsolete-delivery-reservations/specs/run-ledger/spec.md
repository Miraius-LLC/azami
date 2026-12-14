## ADDED Requirements

### Requirement: Exclude obsolete closed-Task reservations from Worker retirement

When auditing a paused Worker generation, the ledger SHALL exclude an ordinary Delivery reservation for a closed Task if the Delivery has no unresolved input. The audit SHALL continue to apply the existing retirement criteria to live reservations, including cancellation notices.

#### Scenario: Closing a Task retires its unused reservation

- **GIVEN** an ordinary Delivery has a reservation and no input was admitted
- **WHEN** the Task has closed and the server audits the reserved generation for retirement
- **THEN** that reservation does not block retirement or authorize a reoffer

#### Scenario: Outstanding live work still needs a fence

- **WHEN** an open Task or an active cancellation notice has an unsettled reservation without a safe reoffer path, or its input remains unresolved
- **THEN** the audit refuses retirement
