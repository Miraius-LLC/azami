# code-enrollment-only Specification

## Purpose

Enroll Clients and Workers through approved codes and scoped credentials.
Keep local Server administration and rollback within their authorized deployments.

## Requirements

### Requirement: Restrict enrollment administration by stored scope

Preview, Decide, ApprovalStatus, and CancelByOperator SHALL verify stored
scope, origin, and current authority before disclosing or changing
protected state. Only server-local administrators SHALL administer
attempts containing Client scope. Enrolled Operators SHALL be permitted
to administer Worker-only attempts and revoke Worker Nodes at their own
origin. Worker and Member bearers SHALL NOT authorize approval.

#### Scenario: Reject a Client effect through every Operator approval entry

- **WHEN** an enrolled Operator attempts to preview, decide, inspect the approval status of, or cancel an attempt containing Client scope
- **THEN** the Server denies each operation without disclosing protected details or changing the attempt
- **AND** an earlier approval handle or a request that selects only the Worker effect grants no access

#### Scenario: Record elapsed expiry before a later refusal

- **GIVEN** one or more attempts have passed their deadlines
- **WHEN** an authorized request passes the target's origin and scope checks and is later refused
- **THEN** the Server MAY mark those attempts as expired and release their digest reservations before returning the refusal
- **AND** these changes reflect the elapsed deadlines

#### Scenario: Approve a Worker and revoke an individual registration

- **WHEN** an active enrolled Operator verifies and approves a Worker-only request at the Operator's origin
- **THEN** the existing requester flow can activate the Worker
- **AND** that Operator can revoke a specified enrolled Worker Node at the same origin without changing unrelated registrations
- **AND** a different origin and Worker or Member bearers are rejected

### Requirement: Restrict revocation to the authorized credential and origin

Only local administrators SHALL revoke a Client selected by credential ID.
An enrolled Operator MAY revoke only the exact authenticated Client used
for the call or a Worker at the same origin. Worker and Member bearers
SHALL NOT authorize revocation.

#### Scenario: Revoke the exact Client credential used on this call

- **WHEN** an enrolled Operator requests self-revocation
- **THEN** the writer checks the live authenticated Client record and its canonical origin in the same transaction that revokes it
- **AND** a different ID, a different origin, a different credential for the same Operator, or a caller whose authority was revoked first is refused without mutation
- **AND** the shared deployment Operator principal and a caller-supplied ID do not grant this authority

#### Scenario: Lose the result of Client self-revocation

- **WHEN** the self-revocation result is lost after dispatch
- **THEN** Azami reports an unknown outcome with the canonical origin and the non-secret Client credential ID resolved from the authenticated record before dispatch
- **AND** rejection of a retry with the possibly revoked credential does not establish success

### Requirement: Inspect a Client after an uncertain self-revocation

The protected server-local management entry SHALL let the administrator
look up a Client's current status by canonical origin and credential ID
without an Operator bearer. It SHALL distinguish active, revoked, and
unknown ID without mutating the registry.

#### Scenario: Inspect when the only Operator credential is unusable

- **GIVEN** the only Operator loses the self-revocation response after the write commits
- **WHEN** the administrator uses the reported origin and ID on the selected deployment's protected local entry
- **THEN** the entry reports revoked without claiming that this proves which call revoked the credential
- **AND** an active row reports active, an absent row reports unknown ID, and an origin mismatch is refused

### Requirement: Keep bootstrap authority on the Server host

Azami SHALL restrict bootstrap authority to the running Server's
deployment-specific Unix socket in a private runtime directory on Linux
and macOS. Both endpoints SHALL check the OS-verified peer UID against
the Server service UID. Processes sharing that UID share this authority.
Bootstrap SHALL NOT authorize the ordinary API. A container SHALL keep
its own runtime directory and expose no management port.

#### Scenario: Recover administration locally

- **WHEN** the first Operator must be enrolled or all enrolled Operator credentials are unavailable
- **THEN** the server-local administrator can approve a fresh Client enrollment through the existing code flow
- **AND** unrelated active registrations and Ledger history remain
- **AND** bootstrap cannot perform ordinary authenticated API operations

### Requirement: Bind local administration to the selected deployment

The management command SHALL bind the connected Server instance to the
selected protected runtime directory and public HTTPS origin before
accessing protected state. The Server SHALL match attempts and decisions
to that origin.

#### Scenario: Select the wrong or replaced management endpoint

- **GIVEN** two deployments on the same host, or a management endpoint that has been replaced since selection
- **WHEN** the command cannot verify the peer UID, protected directory and socket, running instance, selected deployment, or attempt origin
- **THEN** the request is refused before disclosing protected details or making a change
- **AND** it does not fall back to HTTPS administration

#### Scenario: Fail to start with local administration

- **WHEN** a Server configured for local administration cannot establish the protected runtime directory, socket, instance identity, or peer verification
- **THEN** startup fails before Ready with local recovery guidance
- **AND** no alternate management listener is exposed

#### Scenario: Separate legacy authority during staged development

- **GIVEN** a stage 1 or 2 development build retains a legacy static Client credential
- **WHEN** that credential is presented
- **THEN** it can authorize only retained legacy ordinary API and pairing operations
- **AND** it cannot administer code enrollment or connect as a local administrator
- **AND** a stage 3 build also rejects that credential for ordinary API and pairing operations and rejects its retired settings

#### Scenario: Reset after restoring a backup

- **WHEN** the Server is in enrollment recovery mode after a backup restore
- **THEN** only server-local administration with the required fresh bootstrap authority can reset the registry
- **AND** the reset retains Ledger history and the existing lost-result retry behavior
- **AND** the ordinary API remains unavailable until the deployment leaves recovery mode

### Requirement: Preserve bootstrap retirement across registry resets

The Server SHALL record the previous bootstrap authority's identifier
atomically with a successful reset. A later reset SHALL reject any
retired bootstrap authority. In the completed-reset state a matching
retry SHALL acknowledge the existing result without applying reset again.

#### Scenario: Reset repeatedly and recover a lost reply

- **GIVEN** successful resets retire bootstrap A and then B in the same Ledger
- **WHEN** a later recovery attempts to reuse A or B
- **THEN** the reset is rejected without mutation
- **AND** if the latest successful reset response is lost, the same replacement authority in its completed-reset state can confirm the result without an additional reset

### Requirement: Select enrolled Client credentials on supported systems

Azami SHALL select stored credentials for an explicitly authorized
Operator operation at the resolved origin, including noninteractive
invocations. Member selection SHALL retain its current authority checks.
Enrollment and subsequent commands SHALL use the same exact-origin trust
policy.

#### Scenario: Use an enrolled Operator in automation

- **WHEN** an explicit Operator command runs without a terminal and an enrolled credential is available for the resolved origin
- **THEN** the normal Operator path can use the credential without reading stdin
- **AND** a Member command does not inherit that authority

### Requirement: Finish Windows registration through protected stores

Windows SHALL use Credential Manager for active Client and Worker
credentials and protected LocalAppData for pending state. On partial
local completion, pending SHALL remain until each activated credential
and its effective origin can be reopened and confirmed.

#### Scenario: Resume Operator and combined enrollment on Windows

- **WHEN** a Windows Client-only or combined registration is interrupted around Complete or local publication
- **THEN** a retry uses the same attempt and verifies each activated scope without starting a duplicate registration
- **AND** the final credentials remain accessible after process restart through their proper origin and scope
- **AND** pending state is cleared only after both credential selection and saved origin are confirmed

### Requirement: Accept the retired authentication surface only in the prior deployment

The v0.0.3 release SHALL use code enrollment on an independently verified
fresh Ledger with matching Server, Worker, and CLI builds. It SHALL
reject legacy pairing and static Worker authentication, manual token
input and selection, and both legacy rebind target formats. It SHALL
preserve current short rebind references and recorded-result matching.
The new baseline SHALL retain the schema and recovery rules for new
enrollments and SHALL copy no old registrations, attempts, or results.

#### Scenario: Qualify the replacement on fresh storage

- **WHEN** a matching deployment starts with an empty SQLite or PostgreSQL Ledger
- **THEN** a local administrator approves the first Client code and the requester completes enrollment and confirms the saved credential before the first ordinary Operator read over verified HTTPS
- **AND** retired authentication paths are rejected without creating registrations or changing seats
- **AND** current short-reference rebind execution and result lookup continue to work

### Requirement: Preserve the prior deployment for rollback

The prior Ledger, matching artifacts, effective configuration and origin,
credential and pending stores, and services SHALL remain available
together for rollback.

#### Scenario: Keep the prior credential selection usable for rollback

- **GIVEN** new and prior deployments can be selected from the same machine
- **WHEN** a Client and Worker enroll in the candidate and the operator rolls back
- **THEN** the prior deployment's selected credentials, effective and saved origins, and pending state are unchanged and the original authenticated operation works
- **AND** the deployments use separate HTTPS origins with isolated profile state, or use the same origin only with equivalent protected-store isolation verified on each affected native backend
