## ADDED Requirements

### Requirement: Resolve the implicit Herdr socket consistently

Setup, new Worker service registration, and Worker startup SHALL share
Herdr socket selection. Explicit socket paths and saved registrations
SHALL retain precedence. A valid `HERDR_SESSION` fixes the endpoint even
before the session starts. Implicit selection SHALL prefer a listening
unnamed socket, then a listening main socket, then the unnamed path.
Setup and service registration SHALL probe the selected endpoint.

#### Scenario: Only main is listening

- **WHEN** socket selection is implicit, the unnamed socket is definitively unavailable, and the main socket accepts connections
- **THEN** Azami selects the main socket

#### Scenario: Both sockets have stopped

- **WHEN** socket selection is implicit and neither socket has a listener
- **THEN** the Worker waits for Herdr at the unnamed path

#### Scenario: The requested session has not started

- **WHEN** a valid `HERDR_SESSION` selects an unavailable session and no explicit socket path was supplied
- **THEN** the Worker waits at that session's socket
- **AND** setup reports the selected endpoint's probe failure without changing sessions

#### Scenario: The requested session name is invalid

- **WHEN** `HERDR_SESSION` would select the endpoint but has invalid syntax
- **THEN** Azami reports a configuration error with instructions to correct or unset the variable
