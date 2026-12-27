## ADDED Requirements

### Requirement: Keep credentials scoped during a fresh deployment cutover

Saved credentials SHALL remain scoped to their canonical server origin and
credential scope. The fresh v0.0.3 deployment SHALL use a different origin
and fresh credentials. Azami SHALL leave stored credentials for the old
deployment intact. An interactive Client SHALL use the native credential
store when available. A Worker SHALL use the existing owner-only file.

#### Scenario: Select the effective origins for the public cutover

- **WHEN** the proposed origin normalizes to the previous deployment's origin
- **THEN** the documented cutover stops before using credentials and requires a distinct origin
- **AND** ordinary same-origin lookup remains available when a development replacement deliberately retains the deployment

#### Scenario: Prepare the Operator terminal for a fresh deployment

- **WHEN** the Operator prepares to pair Workers for the new deployment
- **THEN** the cutover instructions obtain the new Operator token, update its explicit input source, check the effective origin and credential provenance, and confirm an authenticated read before pairing
- **AND** they identify Worker enrollment as a separate operation

#### Scenario: Enroll and restart a Worker without a desktop session

- **WHEN** a Worker joins a fresh deployment on Linux with no accessible session keyring
- **THEN** it saves its credential in the protected file and can restart using the same account and data directory
- **AND** it requires no desktop service, kernel keyring setup, or new option

#### Scenario: Native storage is unavailable to a Client

- **WHEN** a Client has no explicit credential and the native store is unavailable
- **THEN** the existing protected file for that origin may supply a Client credential
- **AND** configuration explanation reports `protected_file` when it selects that file, and the documentation directs a Client with no saved credential to the new Server's explicit token input
- **AND** an unconfirmed native write SHALL return failure without creating a second copy

#### Scenario: Start with a missing or rejected Worker credential

- **WHEN** the Worker starts without an enrollment for the selected origin, or the server definitively rejects its saved credential
- **THEN** it distinguishes the local miss from remote rejection and gives the existing fresh pairing and join path
- **AND** it leaves saved state intact, discloses no secret, and does not infer the age of the credential from the rejection
