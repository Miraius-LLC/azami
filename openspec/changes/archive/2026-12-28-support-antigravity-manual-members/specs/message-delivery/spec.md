## ADDED Requirements

### Requirement: Keep owned Antigravity Members manual

Azami SHALL apply the shared manual-only Delivery policy to owned
Antigravity targets and preserve eligible automatic routes on the same Node.

#### Scenario: Assign work on a mixed Node

- **WHEN** a mixed Node serves an owned Antigravity Member and eligible automatic targets, including during retry and recovery
- **THEN** the Antigravity Member can use Task list and write a Result
- **AND** any Antigravity offer defers without retaining capacity, generating a permit, submitting input or producing a Receipt
- **AND** eligible Claude Code Task and Message Deliveries and valid Receipts continue
