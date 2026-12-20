## ADDED Requirements

### Requirement: Guide retries after a Delivery input lease refusal

For a recognized `delivery_input_lease_active` refusal, the CLI SHALL report
exit status 5 and `retry_safe: true`. The caller can repeat the same operation
after the lease and grace period expire.

#### Scenario: The Server includes a deadline

- **WHEN** the caller receives an active input lease diagnostic with a deadline
- **THEN** terminal output tells the caller to wait approximately the remaining whole seconds before repeating the same command
- **AND** the abandonment JSON diagnostic preserves `abandon_after_unix_ms`

#### Scenario: The Server omits the deadline

- **WHEN** the caller receives an active input lease diagnostic without a deadline
- **THEN** terminal output tells the caller to repeat the same command after the lease and grace period expire
