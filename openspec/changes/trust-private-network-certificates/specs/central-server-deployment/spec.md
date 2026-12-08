## ADDED Requirements

### Requirement: Bootstrap the first Operator with a one-time code

Before enrolling the first Operator, the server SHALL expose a
one-time bootstrap code in its startup log. It SHALL expire the code and
invalidate it on restart. It SHALL consume the code in the same
transaction as the first Operator enrollment and disable
bootstrap enrollment after success.

#### Scenario: Enroll the first Operator without an existing credential

- **WHEN** no Operator exists and a person with trusted server log access uses the active bootstrap code
- **THEN** the server enrolls the first Operator with the deployment's enrollment approval permission
- **AND** the code cannot authorize any later enrollment

### Requirement: Offer private address candidates without changing TLS policy

Setup SHALL offer detected private interface addresses and manual entry
alongside loopback without favoring a network provider. A non-loopback
listener SHALL still require TLS and authentication.

#### Scenario: Discover a LAN and a private overlay

- **WHEN** both a LAN and a private overlay address are available locally
- **THEN** setup lists both as candidates under the same rules
