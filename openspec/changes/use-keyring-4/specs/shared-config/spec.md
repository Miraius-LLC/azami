## ADDED Requirements

### Requirement: Keep credentials scoped during a fresh deployment cutover

Saved credentials SHALL remain scoped to their canonical server origin and
credential scope. The fresh v0.0.3 deployment SHALL use a different origin
and fresh credentials. Azami SHALL leave stored credentials for the old
deployment intact. An interactive Client SHALL use the native credential
store when available. A Worker SHALL use the existing owner-only file.

#### Scenario: Enroll and restart a Worker without a desktop session

- **WHEN** a Worker joins a fresh deployment on Linux with no accessible session keyring
- **THEN** it saves its credential in the protected file and can restart using the same account and data directory
- **AND** it requires no desktop service, kernel keyring setup, or new option

#### Scenario: Native storage is unavailable to a Client

- **WHEN** a Client has no explicit credential and the native store is unavailable
- **THEN** the existing protected file for that origin may supply a Client credential
- **AND** an unconfirmed native write SHALL return failure without creating a second copy

#### Scenario: Start with a missing or rejected Worker credential

- **WHEN** the Worker starts without an enrollment for the selected origin, or the server definitively rejects its saved credential
- **THEN** it distinguishes the local miss from remote rejection and gives the existing fresh pairing and join path
- **AND** it leaves saved state intact, discloses no secret, and does not infer the age of the credential from the rejection
