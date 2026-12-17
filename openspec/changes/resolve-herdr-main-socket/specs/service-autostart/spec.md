## ADDED Requirements

### Requirement: Resolve the implicit Herdr socket consistently

Setup, new Worker service registration, and Worker startup SHALL share
Herdr socket selection. Explicit socket paths and saved registrations
SHALL retain precedence. After explicit paths, a valid `HERDR_SESSION`
SHALL select that session alone. Implicit selection SHALL consider the
named main socket if the unnamed path is missing, is not a Unix socket,
or has no listener. Setup and service installation SHALL verify the
selected socket through the existing read-only request.

#### Scenario: The unnamed socket has no listener

- **WHEN** socket selection is implicit, an old unnamed socket remains with no listener, and the named main socket exists
- **THEN** setup and new service registration verify the named main socket
- **AND** Worker startup resolves the same path

#### Scenario: Both sockets are listening

- **WHEN** socket selection is implicit and both sockets are listening
- **THEN** the unnamed socket remains the selected path

#### Scenario: The requested session is unavailable

- **WHEN** `HERDR_SESSION` selects an unavailable session and no explicit socket path was supplied
- **THEN** setup reports the provider failure and its recovery command without trying another session
