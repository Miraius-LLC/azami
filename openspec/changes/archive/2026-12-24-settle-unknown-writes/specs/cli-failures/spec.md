## ADDED Requirements

### Requirement: Reconcile routine writes with their original identity

The CLI SHALL settle eligible writes with the original Command ID and
input, within the configured invocation deadline. If an eligible write
remains uncertain, the CLI SHALL identify the exact repeat command
without changing the existing `retry_safe` classification.

#### Scenario: Member addition commits before the response is lost

- **WHEN** the server records a Member addition and its response is lost
- **THEN** the CLI returns the recorded result after a successful replay
- **AND** the Ledger contains a single record for the command

#### Scenario: Exact repeat remains available

- **WHEN** recovery of an eligible command cannot settle the outcome
- **THEN** the CLI returns `client_outcome_unknown` with exit code 9 and `retry_safe: false`
- **AND** it provides `retry_same_command` with the original Command ID and input options
- **AND** it instructs the caller to supply the original stdin when required

#### Scenario: Seat verification fails after Prepare

- **WHEN** a prepared Member write fails the local seat recheck before sending Execute
- **THEN** the CLI reports the original typed verification failure and its recovery guidance
- **AND** a temporary observation failure or verification timeout is retry-safe
- **AND** the CLI sends neither Execute nor an outcome lookup
