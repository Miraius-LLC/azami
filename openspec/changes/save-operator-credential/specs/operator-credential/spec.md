## ADDED Requirements

### Requirement: Manage the local Operator token by origin

The CLI SHALL expose local save and forget operations for the effective
Operator origin. Save SHALL accept standard input, hide input at a terminal,
and reject empty or invalid tokens. Outputs SHALL omit token values.

#### Scenario: Save then run a configured Operator command

- **WHEN** the Operator saves a token with `azami operator save`
- **THEN** a configured Operator command can use it for that canonical origin with redirected standard input and without `AZAMI_TOKEN`
- **AND** an explicit token still takes precedence and the server still authenticates it

#### Scenario: Forget the saved token

- **WHEN** the Operator runs `azami operator forget`
- **THEN** the CLI removes the stored Client credentials for that origin or reports which removal could not be confirmed
- **AND** it leaves other origins, Worker credentials, explicit inputs, and server-side credentials unchanged

#### Scenario: Invalid origin or input

- **WHEN** the configured origin or the supplied token is invalid, or terminal input is interrupted before save
- **THEN** the CLI explains the failure without disclosing input or changing the saved credential
