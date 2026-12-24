## ADDED Requirements

### Requirement: Manage the local Operator token by origin

The CLI SHALL expose local save and forget operations for the effective
Operator origin. Save SHALL accept standard input, hide input at a terminal,
and reject empty or invalid tokens. Outputs SHALL omit token values.

#### Scenario: Save then run a configured Operator command

- **WHEN** the Operator saves a token with `azami operator save`
- **THEN** a configured Operator command can use it for that canonical origin with terminal standard input and without `AZAMI_TOKEN`
- **AND** neither configured Operator commands nor configuration explanation inspect the saved store with non-terminal standard input
- **AND** an explicit token still takes precedence and the server still authenticates it

#### Scenario: Save while the keyring is unavailable

- **WHEN** the Operator saves to the protected file
- **THEN** the CLI identifies the storage used and warns that an existing keyring entry may take precedence when keyring access returns

#### Scenario: Save after keyring access returns

- **WHEN** a keyring write succeeds for an origin
- **THEN** the CLI removes the protected Client file for the same origin
- **AND** if cleanup cannot be confirmed, the CLI reports the confirmed keyring save and the unconfirmed file cleanup separately

#### Scenario: Forget the saved token

- **WHEN** the Operator runs `azami operator forget`
- **THEN** the CLI attempts both stores independently and reports for each whether removal is confirmed
- **AND** an unknown protected file location is unconfirmed
- **AND** it leaves other origins, Worker credentials, explicit inputs, and server-side credentials unchanged

#### Scenario: Invalid origin or input

- **WHEN** the configured origin or the supplied token is invalid, the input is an unresolved 1Password reference, or terminal input is interrupted before save
- **THEN** the CLI explains the failure without disclosing input or changing the saved credential
