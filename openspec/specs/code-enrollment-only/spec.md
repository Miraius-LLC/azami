# code-enrollment-only Specification

## Purpose

Enroll Worker Nodes through locally approved codes and scoped credentials.
Keep local Server administration and rollback within their authorized deployments.

## Requirements

### Requirement: Restrict enrollment administration by stored scope

Server-local enrollment administration (`azami server node`) SHALL verify
stored scope, origin, and current local authority before disclosing or
changing protected state. The Server SHALL accept only Worker-scope
registration attempts and SHALL allow only server-local administrators to
preview, approve, cancel, list, or revoke Worker Nodes at the selected
deployment origin. Worker and Member bearers SHALL NOT authorize approval
or revocation.

#### Scenario: Reject a non-Worker enrollment scope

- **WHEN** an enrollment request or administrative action targets a non-Worker scope
- **THEN** the Server refuses the operation without disclosing protected details or changing the attempt
- **AND** an earlier approval handle or a request that selects only the Worker effect grants no access

#### Scenario: Record elapsed expiry before a later refusal

- **GIVEN** one or more attempts have passed their deadlines
- **WHEN** an authorized request passes the target's origin and scope checks and is later refused
- **THEN** the Server MAY mark those attempts as expired and release their digest reservations before returning the refusal
- **AND** these changes reflect the elapsed deadlines

#### Scenario: Approve a Worker and revoke an individual registration

- **WHEN** a server-local administrator verifies and approves a Worker request at the deployment's origin
- **THEN** the existing requester flow can activate the Worker Node
- **AND** the local administrator can revoke a specified enrolled Worker Node at the same origin without changing unrelated registrations
- **AND** a different origin and Worker or Member bearers are rejected

### Requirement: Keep bootstrap authority on the Server host

Azami SHALL restrict local enrollment administration to the running
Server's deployment-specific Unix socket in a private runtime directory on
Linux and macOS. Both endpoints SHALL check the OS-verified peer UID
against the Server service UID. Processes sharing that UID share this
authority. Local administration SHALL NOT authorize the ordinary API. A
container SHALL keep its own runtime directory and expose no management
port.

#### Scenario: Administer Node registrations locally

- **WHEN** a Worker Node must be approved or revoked on the Server host
- **THEN** the server-local administrator can run `azami server node` over the deployment's protected Unix socket
- **AND** unrelated active registrations and Ledger history remain
- **AND** the management socket cannot perform ordinary authenticated API operations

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

#### Scenario: Reset after restoring a backup

- **WHEN** the Server is in enrollment recovery mode after a backup restore
- **THEN** only server-local administration (`azami server node delete --all`) with the required fresh bootstrap authority on the selected deployment can reset the registry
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

### Requirement: Finish Windows registration through protected stores

Windows SHALL use Credential Manager for active Worker credentials and
protected LocalAppData for pending registration state. On partial local
completion, pending state SHALL remain until the activated Worker
credential and its effective origin can be reopened and confirmed.

#### Scenario: Resume Worker enrollment on Windows

- **WHEN** a Windows Worker registration is interrupted around Complete or local publication
- **THEN** a retry uses the same attempt and verifies the activated Worker credential without starting a duplicate registration
- **AND** the final credential remains accessible after process restart through its proper origin and scope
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
- **THEN** a local administrator approves the Worker Node code and the requester completes `azami node add` and confirms the saved credential over verified HTTPS
- **AND** retired authentication paths are rejected without creating registrations or changing seats
- **AND** current short-reference rebind execution and result lookup continue to work

### Requirement: Preserve the prior deployment for rollback

The prior Ledger, matching artifacts, effective configuration and origin,
credential and pending stores, and services SHALL remain available
together for rollback.

#### Scenario: Keep the prior credential selection usable for rollback

- **GIVEN** new and prior deployments can be selected from the same machine
- **WHEN** a Worker Node enrolls in the candidate and the operator rolls back
- **THEN** the prior deployment's selected credentials, effective and saved origins, and pending state are unchanged and the original authenticated operation works
- **AND** the deployments use separate HTTPS origins with isolated profile state, or use the same origin only with equivalent protected-store isolation verified on each affected native backend
