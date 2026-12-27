## ADDED Requirements

### Requirement: Wait for capacity when resolving managed window targets

Read-only window lookups through the managed Worker SHALL wait for capacity within the existing local observation deadline. A lookup waiting for capacity SHALL leave seat continuation and reconnect available.

#### Scenario: Concurrent lookups fill the available capacity

- **WHEN** a lookup reaches a managed Worker whose lookup capacity is in use
- **THEN** the Worker makes it eligible as capacity becomes available before its deadline
- **AND** continuation and reconnect can proceed while the lookup waits

#### Scenario: A lookup expires before producing an observation

- **WHEN** the local observation deadline expires while a lookup is waiting
- **THEN** the caller receives a timeout distinct from a completed lookup with no matching window
