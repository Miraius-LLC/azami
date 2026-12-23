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

### Requirement: Send deployment-wide announcements through local administration

The Server SHALL permit a deployment-wide announcement only through its
protected administration entry point. An administrator SHALL review
the active coordinator audience and skipped unseated Teams and confirm
the exact audience and body. The existing Message delivery stage,
Command ID reconciliation, and recipient scope SHALL apply.

#### Scenario: Announce to all active coordinators

- **WHEN** a local administrator confirms the reviewed announcement and the audience still matches at commit
- **THEN** the Server records the announcement once and uses ordinary Message delivery for those coordinators
- **AND** an original Command ID lookup shows the recorded outcome without sending again

#### Scenario: The reviewed audience changes

- **WHEN** a coordinator placement changes between review and commit
- **THEN** confirmation is refused and no new recipient receives input
- **AND** the administrator can review the current audience before deciding again

#### Scenario: A remote caller attempts a deployment-wide send

- **WHEN** a Node, a Member, or a former Operator Client requests administrative announcement authority
- **THEN** it is refused without writing a Message
- **AND** authorized Member announcements remain available under their existing recipient rules

### Requirement: Recover a lost coordinator through local administration

The Server SHALL allow its local administrator to recover one explicitly
selected Team's coordinator through the existing verified rebind checks
and writer. Confirmation SHALL bind the immutable Team ID, the original
placement, the replacement binding and its revision, and the Command ID.

#### Scenario: The previous coordinator session is gone

- **WHEN** the authorized local administrator confirms the exact replacement and the writer revalidates a stale old placement and a current replacement at the same Node and target
- **THEN** recovery preserves the Member ID, Role, Tasks, Messages, and earlier delivery evidence and records one placement change
- **AND** ordinary continuation remains available when its existing proof holds

#### Scenario: Recovery evidence changes or is incomplete

- **WHEN** the old session is still live, an observation is missing, the replacement belongs to another Node or target, or the reviewed revisions changed before commit
- **THEN** the request changes no seat, gives no new authority, and requires a fresh review before confirmation

#### Scenario: The administrator loses the reply

- **WHEN** the administrator looks up the recovery by the original Team ID and Command ID
- **THEN** the Server returns the recorded placement outcome if present without creating a placement, notice, or input attempt

#### Scenario: A remote caller tries to recover a coordinator without continuity proof

- **WHEN** a Node, a Member, or a former Operator Client calls the retired privileged recovery
- **THEN** the Server refuses the request without disclosing a replacement target or changing a seat
