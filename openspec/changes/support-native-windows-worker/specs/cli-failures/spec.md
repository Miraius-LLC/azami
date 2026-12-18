## MODIFIED Requirements

### Requirement: Refuse unavailable local protected state on Windows

On Windows, a valid invocation requiring protected local state outside the
supported manual Worker path SHALL report `local_protected_state_unsupported`, exit 69, and
`retry_safe: false` in terminal and JSON. Refusal SHALL preserve existing
state and precede terminal checks, input, backend access, locks, file
changes, RPCs and credential fallback once the unsupported operation is
identified. Saved Operator credentials remain outside the supported path.

#### Scenario: Use protected state for manual Worker work

- **WHEN** a standard Windows 11 x64 user runs approved-code Worker enrollment or recovery, uses exact-origin Worker CA import or trust, starts a foreground Worker, or runs an authorized manual Member command
- **THEN** the CLI uses the supported Worker Credential Manager and protected file paths as needed by that operation

#### Scenario: Preserve argument syntax failures

- **WHEN** Clap rejects the arguments for an operation that would require protected local state
- **THEN** the CLI reports the ordinary parser failure

#### Scenario: Refuse enrollment that requires protected storage

- **WHEN** a Windows invocation starts or resumes Operator or combined enrollment, approval requiring protected state, or legacy Worker pairing
- **THEN** the CLI reports the typed refusal before preparing local state, checking for a terminal, or sending a handshake, lookup, or mutation RPC
- **AND** an existing attempt can still be recovered on its supported environment

#### Scenario: Refuse saving or forgetting a credential

- **WHEN** a Windows invocation requests a protected credential save or removal outside supported Worker enrollment and recovery
- **THEN** the CLI reports the typed refusal and leaves the profile and existing credential contents untouched

#### Scenario: Keep a private trust requirement

- **WHEN** a Windows invocation needs an exact-origin private CA but its protected trust path is unsupported, or a supported Worker invocation finds a matching slot that is broken, unreadable, or invalid
- **THEN** the CLI refuses before writing or opening the connection, using the unsupported-state diagnostic for an unsupported path and a typed trust diagnostic for an unusable supported slot
- **AND** the client uses public roots only when absence of the matching slot is established

#### Scenario: Use explicit invocation credentials without local storage

- **WHEN** a Windows Operator invocation accepts an explicit credential and its connection needs no protected local trust
- **THEN** the client uses stdin and then the environment where accepted, ahead of saved credentials, and can make the RPC without creating local protected state

#### Scenario: Preserve the noninteractive missing-credential diagnostic

- **WHEN** a noninteractive Operator invocation has no explicit credential and skips saved credential lookup
- **THEN** the CLI reports the existing missing-credential failure
