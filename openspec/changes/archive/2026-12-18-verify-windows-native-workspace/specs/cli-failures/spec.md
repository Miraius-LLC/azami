## ADDED Requirements

### Requirement: Refuse unavailable local protected state on Windows

On Windows, a valid invocation requiring protected local state SHALL report `local_protected_state_unsupported`, exit 69, and `retry_safe: false`. Terminal and JSON SHALL share that classification. Refusal SHALL precede terminal checks, input reads, backend access, locks, file changes, and RPCs. Existing protected state SHALL remain intact. The typed failure SHALL bypass credential storage fallback.

#### Scenario: Preserve argument syntax failures

- **WHEN** Clap rejects the arguments for an operation that would require protected local state
- **THEN** the CLI reports the ordinary parser failure

#### Scenario: Refuse enrollment that requires protected storage

- **WHEN** a Windows invocation starts or resumes enrollment that needs local protected state
- **THEN** the CLI reports the typed refusal before preparing local state, checking for a terminal, or sending a handshake, lookup, or mutation RPC
- **AND** an existing attempt can still be recovered on its supported environment

#### Scenario: Refuse saving or forgetting a credential

- **WHEN** a Windows invocation requests a protected credential save or removal
- **THEN** the CLI reports the typed refusal and leaves the profile and existing credential contents untouched

#### Scenario: Keep a private trust requirement

- **WHEN** a Windows invocation imports an exact-origin private CA, or its matching trust slot is present, broken, or unreadable
- **THEN** the CLI reports the typed refusal before writing or opening the connection
- **AND** the client uses public roots only when absence of the matching slot is established

#### Scenario: Use explicit invocation credentials without local storage

- **WHEN** a Windows Operator invocation accepts an explicit credential and its connection needs no protected local trust
- **THEN** the client uses stdin and then the environment where accepted, ahead of saved credentials, and can make the RPC without creating local protected state

#### Scenario: Preserve the noninteractive missing-credential diagnostic

- **WHEN** a noninteractive Operator invocation has no explicit credential and skips saved credential lookup
- **THEN** the CLI reports the existing missing-credential failure
