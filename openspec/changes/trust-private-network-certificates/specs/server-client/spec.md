## ADDED Requirements

### Requirement: Enroll Clients and Workers through server approval

Clients and Workers SHALL share one short-code pairing flow across
public CA, Tailscale, and LAN paths. The server SHALL authorize and
record approvals. After bootstrap, only server Operators SHALL approve
enrollment. The server SHALL reject scope beyond the approver's
delegation authority, limit Worker credentials to Worker scope, and
require a separate device secret to redeem approval.

#### Scenario: Approve a Worker

- **WHEN** a server Operator enters the pending Worker's code in a supported approval UI or with `azami approve <code>`
- **THEN** the server records approval for the requested Worker scope and the original Worker obtains its scoped credential
- **AND** Run ownership alone cannot authorize Worker enrollment

#### Scenario: Enforce Client approval authority

- **WHEN** a server Operator approves a pending Client request whose scope they may delegate
- **THEN** the original Client obtains a credential with exactly the requested scope
- **AND** the server refuses requests that exceed the approver's delegation authority or come from an approver using Worker or Member credentials

#### Scenario: Refuse an unsuccessful approval

- **WHEN** the entered code is invalid, approval is denied, or the pairing attempt expires
- **THEN** the enrollment command reports a typed failure and issues no usable credential
- **AND** existing trust and credentials remain intact

### Requirement: Bootstrap the first Operator with a one-time code

Before enrolling the first server Operator, the server SHALL expose a one-time
bootstrap code in its startup log. It SHALL expire the code and invalidate
it on restart. It SHALL consume the code with the first Operator enrollment and SHALL disable bootstrap enrollment once
that enrollment succeeds.

#### Scenario: Enroll the first Operator without an existing credential

- **WHEN** no Operator exists and an operator with trusted server log access uses the active bootstrap code
- **THEN** the server authorizes the first Operator enrollment
- **AND** the code cannot authorize any later enrollment

### Requirement: Bind private endpoint trust to pairing approval

The shared client SHALL use OS trust for HTTPS. Where this trust cannot
establish an endpoint, the server SHALL verify the entered code against
the certificate it presents and the fresh enrollment attempt before the
client saves an origin pin. The short code alone SHALL NOT authorize
redemption. Later
connections SHALL validate the pinned identity without repeating pairing.

#### Scenario: Pin a private server during approved enrollment

- **WHEN** the server verifies that the entered code binds the certificate observed by the new device to the fresh pairing session and requested origin
- **THEN** successful enrollment retains the full server certificate fingerprint for that origin
- **AND** later connections verify the pin, certificate validity, and server identity

#### Scenario: Reject a changed certificate or another origin

- **WHEN** the pinned endpoint presents a different certificate or another origin tries to use the pin
- **THEN** the client rejects the pin for that connection and sends no credential based on it

### Requirement: Offer private address candidates without changing TLS policy

Setup SHALL offer detected private interface addresses and manual entry
alongside loopback without favoring a network provider. A non-loopback
listener SHALL still require TLS and authentication.

#### Scenario: Discover a LAN and a private overlay

- **WHEN** both a LAN and a private overlay address are available locally
- **THEN** setup lists both as candidates under the same rules
