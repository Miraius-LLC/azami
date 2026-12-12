## ADDED Requirements

### Requirement: Provide reasoned Assignment cancellation

The CLI SHALL expose `azami assign cancel ASSIGNMENT --run RUN --reason REASON`
with optional `--as-member` to select the verified coordinator seat. Without
that option it SHALL authenticate as the Operator. The command SHALL use the
standard command identity and failure conventions.

#### Scenario: Recover an Assignment blocked by unknown input

- **WHEN** cancellation fails because Delivery input remains unresolved
- **THEN** the CLI exposes the existing typed failure with the Delivery identity
- **AND** the documented recovery records abandonment before cancellation and Run end
