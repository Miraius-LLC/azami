## ADDED Requirements

### Requirement: Require live verification before approving enrollment

The Client and Worker SHALL share one short-code flow over verified HTTPS.
The CLI SHALL prompt on a terminal, select one exact origin before
authentication, and require a live phrase comparison and separate
affirmative confirmation. The expected phrase SHALL be shown only to
the verified requester and omitted from the approval preview and errors. The Server SHALL bind confirmation to the same
origin, attempt, scopes, and currently authorized approver.

#### Scenario: Approve a combined request

- **WHEN** the approver compares the phrase against the live screen of the intended device they control or have independently verified
- **THEN** approval requires re-entering that phrase and confirming the displayed Node registration and Operator Team management grant
- **AND** the preview shows that the Operator credential does not grant enrollment administration

#### Scenario: No verified device or no selected origin

- **WHEN** the approver cannot compare the live screen, the phrase differs, or the exact Server origin is ambiguous
- **THEN** the CLI does not commit approval

### Requirement: Bound short-code issuance and lookup

The Server SHALL issue a unique, short-lived human code bound to a
separate high-entropy requester secret. It SHALL
enforce deployment-wide active caps and request budgets, per-source start
and polling limits, per-approver lookup limits, and a minimum polling
interval. Budgets and reservations SHALL survive Server restart. The CLI
SHALL keep codes and proofs out of arguments, URLs, and diagnostics.

#### Scenario: Code allocation collides or pending capacity is exhausted

- **WHEN** the candidate code collides or a request would exceed an applicable bound
- **THEN** the Server resamples within a finite allocation budget or returns a retryable refusal
- **AND** it creates neither duplicate active codes nor state for a failed proof

#### Scenario: Polling or invalid proof exhausts a shared budget

- **WHEN** requests behind the same network peer hit the polling or bad-proof budget
- **THEN** an approved requester with valid proof can still use its separate completion budget to resume, confirm saves, and activate

### Requirement: Resume approval independently of the consumed code

The Server SHALL consume a code once when approving, denying or cancelling
its pending attempt. Only the original requester proof MAY resume the
immutable approved attempt within its completion window. The Server
SHALL retain digests, public identifiers, and state for recovery. Receiving
devices SHALL retain their proposed credential secrets locally.

#### Scenario: The approval response or activation response is lost

- **WHEN** the initiating device presents the original proof and immutable attempt during the resume window
- **THEN** the Server reports the current state and original public identifiers without returning or minting a bearer
- **AND** the consumed code cannot authorize another request or resume this one on its own

#### Scenario: Activation succeeded before expiry but the device did not finish

- **WHEN** the resume window has expired and activation or local promotion is unconfirmed
- **THEN** the device retains each active or indeterminate staged bearer and verifies it at the original Server before promoting or discarding it
- **AND** it discards a candidate only when authoritative status establishes non-activation, cancellation before activation, or revocation
- **AND** the same rule applies when one combined credential was already promoted

#### Scenario: Restart or a concurrent terminal transition

- **WHEN** approval or activation races with cancellation, expiry, or revocation, or the Server restarts
- **THEN** durable state and database-time deadlines govern the outcome without reopening codes, extending windows, or bypassing revocation

### Requirement: Limit enrollment administration to the deployment authority

The configured deployment Operator SHALL authorize or revoke registrations.
An enrolled Client SHALL use the existing Operator Team principal and MAY
rotate its own credential. It SHALL have no enrollment administration
authority, including through legacy pairing routes. Worker and Member
credentials SHALL grant neither approval nor revocation authority.

#### Scenario: An enrollment administrator or a registered device is revoked

- **WHEN** administrator authority is revoked or rotated
- **THEN** its unactivated approvals and in-flight activations fail, while active registrations require separate revocation
- **AND** revoking a device registration rejects current and staged credentials for that identity and ends a revoked Worker's live connection

### Requirement: Prevent authority collisions across credential sources

The Server SHALL reserve a scope-independent bearer digest across
candidate attempts and registered credentials. It SHALL reject overlap
with configured static tokens and Worker credentials issued by legacy
pairing. All authentication paths SHALL retain credential provenance
and use it for enrollment administration.

#### Scenario: Two authority sources present the same bearer value

- **WHEN** concurrent attempts, a configured token, or a legacy Worker credential conflict with a candidate value
- **THEN** the Server refuses the conflicting registration or configuration before admitting it
- **AND** any ambiguous authentication is rejected without falling back to a different authority

### Requirement: Preserve authorization when upgrading an existing deployment

The server SHALL keep configured static Client and Worker token hashes
valid with their existing permissions. It SHALL recognize the existing
Client token as the single Operator of the deployment, skip bootstrap
for the existing deployment, and preserve existing Run ownership.

#### Scenario: Continue operating an upgraded deployment

- **WHEN** an existing Client or Worker connects after the upgrade with its configured static token
- **THEN** it keeps its existing access without pairing again
- **AND** the existing Client can approve an additional device for the Operator

### Requirement: Enroll over validated endpoint trust

The first short-code release SHALL use verified HTTPS to the canonical
origin with platform or provisioned trust. It SHALL preserve failed or
abandoned attempts' existing trust and credentials. It SHALL NOT enable
tentative TLS, browser approval, or initial Operator bootstrap.

#### Scenario: Registration encounters an untrusted certificate

- **WHEN** the canonical Server cannot be verified with the configured trust
- **THEN** the Client sends no enrollment proofs or operational credentials and reports the trust failure

### Requirement: Approve both scopes in one explicit enrollment

Combined enrollment SHALL require one approval of both scopes from an
approver authorized for each. Before Complete, the CLI SHALL verify
each candidate is saved and the ordinary resolver will select it at the
effective origin after activation. The Server SHALL verify the requester
proof and both distinct candidate proofs in that one RPC and activate
both credentials atomically.

#### Scenario: Approve both scopes for one machine

- **WHEN** the user explicitly requests both scopes and the Operator confirms the exact combined request
- **THEN** one approval authorizes separate Client and Worker credentials, with distinct identifiers and scopes
- **AND** the Worker receives only Worker authority and no Operator credential

#### Scenario: The approver lacks permission for one scope

- **WHEN** an approver can delegate only part of the combined request
- **THEN** the Server rejects the request without granting either scope

#### Scenario: A completion request contains only one valid scope proof

- **WHEN** the requester proves possession for just one scope of a combined request
- **THEN** the Server rejects the request without persisting a partial result or activating either credential

#### Scenario: One local save is temporarily unavailable

- **WHEN** a combined request is approved and one of its local saves cannot be confirmed
- **THEN** neither new credential becomes active
- **AND** the original requester can resume the same approval within a bounded recovery window without creating a second Worker Node or credential

### Requirement: Preserve authorization through credential maintenance

A compatible reinstall, update, or Server replacement with verified
enrollment continuity SHALL preserve credentials and revocations.
Rotation SHALL verify the current credential and retain its scope
and installation or Node identity until the confirmed replacement is active.
Startup and reinstall SHALL NOT initiate new registration automatically.

#### Scenario: Reuse an enrollment after routine maintenance

- **WHEN** a binary is replaced or the Server is replaced with the verified registry, trusted origin, and valid credentials retained
- **THEN** the Client and Worker reconnect without another approval

#### Scenario: Rotate an active credential

- **WHEN** the owning device proves possession of its active credential and persistence of its scoped successor
- **THEN** the Server activates the successor and retires the predecessor without requiring another approval or extending scope

### Requirement: Keep enrollment out of routine operations

Task and Message operations, Worker reconnect, and same-build Server
restart SHALL use their existing authentication and admission paths.
They SHALL add no enrollment RPC, separate enrollment or budget lookup,
or approval. A busy enrollment path or a local setup failure SHALL NOT
block operations already authorized by existing credentials.

#### Scenario: Enrollment is saturated during routine work

- **WHEN** enrollment is unavailable or at capacity and an enrolled Worker reconnects or an authenticated caller operates on a Task or Message
- **THEN** the operations proceed under their existing authority without consulting enrollment attempt state

### Requirement: Retire pre-issued Worker pairing in two releases

The release introducing code enrollment SHALL retain explicit legacy Worker
pairing issuance and redemption. The following release SHALL remove those
paths only after the rollout and outstanding-input exit checks. The Client
SHALL distinguish absent capability from failed verification or approval.

#### Scenario: An older CLI enrolls during the transition

- **WHEN** a supported preceding CLI calls the legacy pairing path on the transition Server with valid authority and inputs
- **THEN** the Server honors the existing origin, expiry, and scope checks and permits enrollment

#### Scenario: A later release retires the legacy grant

- **WHEN** the rollout is complete, supported workflows have migrated, and outstanding inputs have expired or been revoked
- **THEN** the retired requests receive a permanent unsupported response when admitted
- **AND** existing enrolled Workers retain their credentials, reconnect, and remain revocable
