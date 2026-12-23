## Purpose

Let a machine join through one approved Node registration while keeping
credential administration on the Server host.

## ADDED Requirements

### Requirement: Register an ordinary machine once

The ordinary enrollment and setup flows SHALL request only the Worker
scope. Both `login SERVER` and the compatibility spelling
`login SERVER --with-worker` SHALL invoke that same registration. An
already enrolled machine SHALL continue with its saved Worker credential. Credential replacement SHALL remain an explicit operation.

#### Scenario: Register and restart

- **WHEN** a new requester completes one Server-approved code enrollment
- **THEN** it can start or restart the Worker on the same Node without selecting or storing a Client credential
- **AND** interactive setup makes one registration request for a new Node and no additional request while that credential remains valid
- **AND** either login spelling creates no Client credential and uses a saved Worker credential when available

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

### Requirement: Retire deployment-wide Operator announcements

The Server SHALL refuse a deployment-wide announcement from a former
Operator credential. A seated coordinator SHALL retain
`message write --all` with its existing authorization, audience, and
Delivery rules.

#### Scenario: The coordinator sends to other coordinators

- **WHEN** the current verified coordinator uses `message write --all`
- **THEN** the existing member-scoped announcement is recorded and delivered under its original recipient rules

#### Scenario: A prior CLI attempts a deployment-wide send

- **WHEN** an older CLI or other remote peer submits the former Operator announcement intent
- **THEN** the Server refuses without recording a Message

### Requirement: Keep emergency coordinator rebind isolated

The dedicated Operator coordinator rebind operation and its original
Command ID lookup SHALL retain their existing checks until the emergency
recovery replacement is approved. This exception SHALL confer no
additional daily, enrollment, or Ledger authority.

#### Scenario: Recover an explicitly verified original coordinator

- **WHEN** the existing privileged rebind checks accept the exact Team, old placement and current replacement binding
- **THEN** the original Member, Role, Tasks, Messages, placement evidence and delivery fences are preserved
- **AND** recovery lookup neither creates another placement nor authorizes new input

#### Scenario: A Node attempts to use the emergency exception

- **WHEN** the caller presents only Node authority for an administrative rebind
- **THEN** the request cannot obtain the administrative recovery authority or create a placement
