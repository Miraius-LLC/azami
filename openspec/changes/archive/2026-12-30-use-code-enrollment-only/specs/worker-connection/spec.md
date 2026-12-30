## MODIFIED Requirements

### Requirement: Authorize replacement of an existing Worker enrollment

Approved-code join SHALL require explicit replacement when a Worker
credential already exists at the same origin. It SHALL verify the
existing Worker and Node without opening a connection generation before
requesting replacement. It SHALL preserve the protected pending attempt
across interrupted completion. Worker recovery SHALL verify the stored
credential before repairing its saved origin.

#### Scenario: Require explicit replacement

- **GIVEN** the account has a saved Worker enrollment at the requested origin
- **WHEN** the requester starts approved-code join without explicit replacement
- **THEN** Azami makes no enrollment change and guides the user to same-origin replacement or recovery

#### Scenario: Wait for a concurrent local operation

- **WHEN** another local join or recovery holds the enrollment lock
- **THEN** the command returns the retry-safe `worker_enrollment_busy` failure before making enrollment changes

#### Scenario: Continue after explicit approval

- **GIVEN** a verified Worker enrollment and an explicitly requested replacement at the same origin
- **WHEN** the code request is approved
- **THEN** the new credential is verified for the same Node before local promotion
- **AND** an incomplete attempt keeps its recovery record and does not switch to a different origin

#### Scenario: Join for the first time

- **WHEN** the requester has no existing enrollment at the accepted origin and completes approved-code join
- **THEN** Azami confirms the new Node and origin after verifying saved state

## ADDED Requirements

### Requirement: Acknowledge enrolled Worker administration

Successful approved-code join SHALL acknowledge the Node ID and validated
server origin after confirming saved state. Successful revoke SHALL
acknowledge the requested Node ID and origin after the Server confirms
revocation. Human acknowledgments SHALL be localized. When JSON success
output is supported, its single result SHALL carry `node_id`,
`server_url`, and `status` without a credential value.

#### Scenario: Revoke an enrolled Worker

- **WHEN** an authorized Operator revokes a specific Worker at the configured origin
- **THEN** the CLI reports the confirmed revocation without reading or showing a bearer

### Requirement: Preserve Member exchange failure classification after pairing retirement

Member exchange SHALL authenticate the enrolled Worker and require the
requested Member capability. On authentication rejection, it SHALL use
anonymous code-enrollment capability discovery at the verified origin
to distinguish a supporting peer's rejection from an incompatible peer.
This discovery SHALL grant no authority or Worker generation.

#### Scenario: Distinguish valid, rejected, and incompatible exchange

- **GIVEN** a current peer supports the required exchange
- **WHEN** a valid enrolled Worker requests it
- **THEN** exchange succeeds without legacy pairing discovery
- **AND** a revoked or otherwise rejected Worker on that peer receives remote authentication rejection
- **AND** a peer missing the required discovery or exchange capability is reported as incompatible
- **AND** a trust, transport, or deadline failure keeps its own classification

## REMOVED Requirements

### Requirement: Identify the Worker pairing result

**Reason**: The v0.0.3 cutover removes issuance of legacy pairing input.
**Migration**: Use approved-code enrollment with `azami node add SERVER`.

### Requirement: Explain the next enrollment action without secrets

**Reason**: The pairing command is retired.
**Migration**: Use the existing code registration instructions.

### Requirement: Hide terminal input for Worker join

**Reason**: Join no longer reads a pairing credential.
**Migration**: Use the existing code registration terminal and approval prompts.

### Requirement: Preserve redirected Worker join input

**Reason**: Code registration does not accept previously issued pairing input.
**Migration**: Enroll interactively, then use the saved Worker credential in automation.

### Requirement: Confirm Worker administration without exposing credentials

**Reason**: The previous requirement describes manual credential input.
**Migration**: The enrolled Worker administration requirement preserves acknowledgments for supported operations.
