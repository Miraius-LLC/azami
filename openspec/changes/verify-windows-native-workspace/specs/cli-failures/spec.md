## ADDED Requirements

### Requirement: Refuse unavailable local protected state on Windows

On Windows, an invocation that needs protected local state SHALL report `local_protected_state_unsupported`, exit 69, and `retry_safe: false`. Terminal and JSON output SHALL carry the same classification and safe guidance. Refusal SHALL precede file changes, storage locks, and enrollment mutations. Existing protected state SHALL remain intact and the refusal SHALL bypass all credential storage fallback.

#### Scenario: Refuse enrollment that requires protected storage

- **WHEN** a Windows invocation starts or resumes enrollment that needs local protected state
- **THEN** the CLI reports the typed refusal before preparing local state or sending an enrollment mutation
- **AND** an existing attempt can still be recovered on its supported environment

#### Scenario: Refuse saving or forgetting a credential

- **WHEN** a Windows invocation requests a protected credential save or removal
- **THEN** the CLI reports the typed refusal and leaves the profile and existing credential contents untouched

#### Scenario: Keep a private trust requirement

- **WHEN** a Windows invocation imports or needs an existing exact-origin private CA
- **THEN** the CLI reports the typed refusal before writing or opening the connection
- **AND** the client does not replace the selected private CA with public roots

#### Scenario: Use explicit invocation credentials without local storage

- **WHEN** a Windows Operator invocation accepts an explicit credential and its connection needs no protected local trust
- **THEN** the client uses the existing credential precedence and can make the RPC without creating local protected state
