## Purpose

Let a machine join through one approved Node registration while keeping
credential administration on the Server host.

## ADDED Requirements

### Requirement: Register an ordinary machine once

The ordinary enrollment and setup flows SHALL request only the Worker
scope. An already enrolled machine SHALL continue with its saved Worker
credential. Credential replacement SHALL remain an explicit operation.

#### Scenario: Register and restart

- **WHEN** a new requester completes one Server-approved code enrollment
- **THEN** it can start or restart the Worker on the same Node without selecting or storing a Client credential
- **AND** setup does not request redundant enrollment while that credential remains valid

### Requirement: Administer enrollment on the Server host

Approval, privileged inspection of approval state, revocation,
administrative cancellation, and recovery reset SHALL use the protected
local Server administration entry point. The public requester endpoints
SHALL retain their existing requester-only proof and origin checks.

#### Scenario: Use the local administrator

- **WHEN** the Server administrator approves a new Node or revokes a credential
- **THEN** the existing protected local entry point performs the requested operation without an Operator credential

#### Scenario: Refuse a previous remote approver

- **WHEN** an older CLI or other remote peer uses a former Operator credential to approve a code, inspect approval state, cancel another request, or revoke a credential
- **THEN** the Server refuses and records no approval, cancellation, or revocation

#### Scenario: An approval from before the authority cutover is still incomplete

- **WHEN** a requester presents an unfinished enrollment previously approved by a remote Client
- **THEN** no credential is granted until there is a current local administrator approval
- **AND** recovery of an already completed operation does not perform a new enrollment
