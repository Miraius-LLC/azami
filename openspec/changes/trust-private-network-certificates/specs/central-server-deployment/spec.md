## ADDED Requirements

### Requirement: Bootstrap the first Operator with a one-time code

Only a new deployment without an Operator SHALL enable bootstrap.
The startup log SHALL direct the deployer to `azami server first-code`
without revealing the secret. The server SHALL restrict code retrieval
to local access to the server data directory. It SHALL expire the code,
invalidate it on restart, consume it with the first Operator enrollment,
and disable bootstrap after success.

#### Scenario: Enroll the first Operator without an existing credential

- **WHEN** the deployer retrieves and uses the active code, using `docker compose exec server azami server first-code` on a Compose deployment
- **THEN** the server enrolls the first Operator with enrollment approval permission
- **AND** the code cannot authorize later enrollment and does not appear in server logs

### Requirement: Offer private address candidates without changing TLS policy

Setup SHALL offer detected private interface addresses and manual entry
alongside loopback without favoring a network provider. A non-loopback
listener SHALL still require TLS and authentication.

#### Scenario: Discover a LAN and a private overlay

- **WHEN** both a LAN and a private overlay address are available locally
- **THEN** setup lists both as candidates under the same rules
