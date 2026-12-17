## ADDED Requirements

### Requirement: Resolve the implicit Herdr socket consistently

Setup Worker service detection, new Worker service registration, and
Worker startup SHALL use the same implicit Herdr socket selection. The
resolver SHALL select the named `main` socket when the unnamed socket
path is absent and the named path contains a Unix socket. Explicit
socket settings and saved service registrations SHALL retain precedence.

#### Scenario: Only the named main socket exists

- **WHEN** socket selection is implicit and only the named main socket exists
- **THEN** setup and new service registration verify the named main socket
- **AND** Worker startup resolves the same path

#### Scenario: Both sockets exist

- **WHEN** socket selection is implicit and both paths exist
- **THEN** the unnamed socket remains the selected path
