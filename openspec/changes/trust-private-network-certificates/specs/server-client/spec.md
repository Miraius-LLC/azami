## ADDED Requirements

### Requirement: Enroll Clients and Workers through server approval

`azami login <server>` and `azami worker join <server>` SHALL use the same
pairing flow. The new device displays a short code for entry in the
server Web UI or authenticated CLI. The server SHALL decide and record
approval. Only an Operator SHALL approve a Worker. The original device
redeems approval using a separate secret. The interaction SHALL be the
same on public CA, Tailscale, and LAN paths.

#### Scenario: Approve a Worker

- **WHEN** an Operator enters the pending Worker's code in a supported approval UI or with `azami approve <code>`
- **THEN** the server records approval for the requested Worker scope and the original Worker obtains its scoped credential
- **AND** a caller without Operator authority cannot authorize Worker enrollment

#### Scenario: Refuse an unsuccessful approval

- **WHEN** the entered code is invalid, approval is denied, or the pairing attempt expires
- **THEN** setup reports a typed failure and issues no usable credential
- **AND** existing trust and credentials remain intact

### Requirement: Bootstrap the first Operator with a one-time code

Before enrolling an Operator, the server SHALL expose a one-time
bootstrap code in its startup log. It SHALL consume the code with the
first Operator enrollment and SHALL disable bootstrap enrollment once
that enrollment succeeds.

#### Scenario: Enroll the first Operator without an existing credential

- **WHEN** no Operator exists and an operator with trusted server log access uses the active bootstrap code
- **THEN** the server authorizes the first Operator enrollment
- **AND** the code cannot authorize any later enrollment

### Requirement: Bind private endpoint trust to pairing approval

The shared client SHALL use OS trust for HTTPS. Where this trust cannot
establish an endpoint, pairing SHALL verify the entered code against its own
certificate and the fresh enrollment attempt before saving an origin pin.
A short comparison code alone SHALL NOT authorize redemption. Later
connections SHALL validate the pinned identity without repeating pairing.

#### Scenario: Pin a private server during approved enrollment

- **WHEN** the server verifies that the entered code binds the certificate observed by the new device to the fresh pairing session and requested origin
- **THEN** setup can enroll and retain the full server certificate fingerprint for that origin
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
