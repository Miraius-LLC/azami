## ADDED Requirements

### Requirement: Use one short-code enrollment interaction

Clients and Workers SHALL start pairing from one setup command and display a
short code. A trusted approval surface SHALL identify the requested scope
and present a code for comparison. Credentials SHALL be issued only after
authenticated approval and a valid redemption from the original device.
The same interaction SHALL apply on public CA, Tailscale, and LAN paths.

#### Scenario: Approve enrollment from a trusted surface

- **WHEN** the operator confirms the matching codes and approves the original device's requested scope
- **THEN** setup retrieves and stores the scoped credential and reports completion

#### Scenario: Refuse an unsuccessful approval

- **WHEN** the codes differ, approval is denied, or the pairing attempt expires
- **THEN** setup reports a typed failure and issues no usable credential
- **AND** existing trust and credentials remain intact

### Requirement: Bind private endpoint trust to pairing approval

The shared client SHALL use OS trust for HTTPS. Where this trust cannot
establish an endpoint, pairing SHALL bind the approved session to the
actual server certificate and exact HTTPS origin before saving a pin.
A short comparison code alone SHALL NOT authorize redemption. Later
connections SHALL validate the pinned identity without repeating pairing.

#### Scenario: Pin a private server during approved enrollment

- **WHEN** an independent trusted surface confirms the server identity and the matching fresh pairing session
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
