## ADDED Requirements

### Requirement: Enroll Clients and Workers through server approval

Clients and Workers SHALL share one short-code pairing flow across
public CA, Tailscale, and LAN paths. The server SHALL authorize and
record approvals. After bootstrap, only Operators with the deployment's
enrollment approval permission SHALL approve enrollment. The server SHALL reject scope beyond the approver's
delegation authority and require a separate device secret to redeem
approval.

#### Scenario: Enforce Client approval authority

- **WHEN** an Operator approves a pending Client request whose scope they may delegate by entering its code in the server Web UI or via authenticated `azami approve <code>`
- **THEN** the original Client obtains a credential with exactly the requested scope
- **AND** the server rejects approval based on Run ownership alone or on Worker or Member credentials
- **AND** the server rejects requests beyond the approver's delegation authority

#### Scenario: Refuse an unsuccessful approval

- **WHEN** the entered code is invalid, approval is denied, or the pairing attempt expires
- **THEN** the enrollment command reports a typed failure and issues no usable credential
- **AND** existing trust and credentials remain intact

### Requirement: Bind private endpoint trust to pairing approval

The shared client SHALL use OS trust for HTTPS unless the origin has an
enrolled pin. If OS verification fails for an unpinned origin, only the
pairing exchange MAY proceed on a tentative connection. The server
SHALL verify the entered code against its presented certificate and the
fresh attempt. The client SHALL send no operational credentials before
verification and approval. Later connections SHALL validate a stored
pin without repeating pairing.

#### Scenario: Pin a private server during approved enrollment

- **WHEN** the server verifies that the entered code binds the certificate observed by the new device to the fresh pairing session and requested origin
- **THEN** the client establishes an origin-scoped pin from the approved certificate
- **AND** later connections verify the pin, certificate validity, and server identity

#### Scenario: Reject a changed certificate or another origin

- **WHEN** the pinned endpoint presents a different certificate or another origin tries to use the pin
- **THEN** the client rejects the pin for that connection and sends no credential based on it
