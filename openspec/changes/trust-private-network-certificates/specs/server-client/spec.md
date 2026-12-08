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
- **THEN** the Client is enrolled as another device of the same Operator with exactly the requested scope
- **AND** the server rejects approval based on Run ownership alone or on Worker or Member credentials
- **AND** the server rejects requests beyond the approver's delegation authority

#### Scenario: Refuse an unsuccessful approval

- **WHEN** the entered code is invalid, approval is denied, or the pairing attempt expires
- **THEN** the enrollment command reports a typed failure and issues no usable credential
- **AND** existing trust and credentials remain intact

### Requirement: Preserve authorization when upgrading an existing deployment

The server SHALL keep configured static Client and Worker token hashes
valid with their existing permissions. It SHALL recognize the existing
Client token as the single Operator of the deployment, skip bootstrap
for the existing deployment, and preserve existing Run ownership.

#### Scenario: Continue operating an upgraded deployment

- **WHEN** an existing Client or Worker connects after the upgrade with its configured static token
- **THEN** it keeps its existing access without pairing again
- **AND** the existing Client can approve an additional device for the Operator

### Requirement: Bind private endpoint trust to pairing approval

The shared client SHALL use OS trust unless the origin has a pin.
Only an explicit pairing or re-pairing exchange MAY use a tentative
connection after verification fails. The server SHALL verify the
entered code against its presented certificate and the fresh attempt.
The client SHALL withhold operational credentials until verification
and approval, and check any stored pin on later connections.

#### Scenario: Pin a private server during approved enrollment

- **WHEN** the server verifies that the entered code binds the certificate observed by the new device to the fresh pairing session and requested origin
- **THEN** the client establishes an origin-scoped pin from the approved certificate
- **AND** later connections verify the pin, certificate validity, and server identity

#### Scenario: Reject a changed certificate or another origin

- **WHEN** the pinned endpoint presents a different certificate or another origin tries to use the pin
- **THEN** the client rejects the connection and sends no operational credential

#### Scenario: Re-pair an origin after certificate replacement

- **WHEN** the device explicitly starts pairing again and the server approves the replacement certificate for the same origin
- **THEN** successful enrollment replaces the stored pin and device credential and the server revokes the superseded device credential
- **AND** a failed or abandoned attempt leaves the existing pin and credential intact
