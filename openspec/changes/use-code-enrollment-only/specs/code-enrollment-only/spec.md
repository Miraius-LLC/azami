## ADDED Requirements

### Requirement: Restrict enrollment administration by stored scope

Preview, Decide, ApprovalStatus, and CancelByOperator SHALL verify stored
scope, origin, and current authority before disclosing or changing
protected state. Only server-local administrators SHALL administer
attempts containing Client scope. Enrolled Operators SHALL be permitted
to administer Worker-only attempts at their own origin and revoke an
individual enrolled Client credential or Worker Node. Worker and Member
bearers SHALL NOT authorize approval or revocation.

#### Scenario: Reject a Client effect through every Operator approval entry

- **WHEN** an enrolled Operator attempts to preview, decide, inspect the approval status of, or cancel an attempt containing Client scope
- **THEN** the Server denies each operation without disclosing protected details or changing the attempt
- **AND** an earlier approval handle or a request that selects only the Worker effect grants no access

#### Scenario: Approve a Worker and revoke an individual registration

- **WHEN** an active enrolled Operator verifies and approves a Worker-only request at the Operator's origin
- **THEN** the existing requester flow can activate the Worker
- **AND** that Operator can revoke a specified enrolled Client credential or Worker Node without changing bootstrap authority or invalidating unrelated registrations
- **AND** the same approval and revocation operations reject Worker and Member bearers

### Requirement: Keep bootstrap authority on the Server host

Azami SHALL restrict bootstrap authority to a protected local management
entry on the Server host and SHALL reject it on the ordinary API.

#### Scenario: Recover administration locally

- **WHEN** the first Operator must be enrolled or all enrolled Operator credentials are unavailable
- **THEN** the server-local administrator can approve a fresh Client enrollment through the existing code and verification-phrase flow
- **AND** unrelated active registrations and Ledger history remain
- **AND** bootstrap cannot perform ordinary authenticated API operations

#### Scenario: Reset after restoring a backup

- **WHEN** the Server is in enrollment recovery mode after a backup restore
- **THEN** only server-local administration with the required fresh bootstrap authority can reset the registry
- **AND** the reset retains Ledger history and the existing lost-result retry behavior
- **AND** the ordinary API remains unavailable until the deployment leaves recovery mode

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
The prior Ledger, versioned artifacts, and configuration SHALL remain
available together for rollback.

#### Scenario: Qualify the replacement on fresh storage

- **WHEN** a matching deployment starts with an empty SQLite or PostgreSQL Ledger
- **THEN** a local administrator can approve the first Operator over the supported enrollment workflow, and that Operator can perform ordinary authenticated operations over verified HTTPS
- **AND** retired authentication paths are rejected without creating registrations or changing seats
- **AND** current short-reference rebind execution and result lookup continue to work
