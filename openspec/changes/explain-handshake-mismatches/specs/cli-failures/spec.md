## MODIFIED Requirements

### Requirement: Report failures writing command results

If writing a completed command's result fails, the CLI SHALL report the
output failure on standard error and mark retry as unsafe. The command may
already have taken effect.

#### Scenario: Fail to write a command result

- **WHEN** a command completes and its result cannot be written to standard output
- **THEN** the CLI reports `output_failed` on standard error and exits with status 74
- **AND** the diagnostic marks retry as unsafe because the command may already have taken effect

#### Scenario: Check an incompatible protocol version

- **WHEN** a protocol incompatibility is reported without a received handshake
- **THEN** it suggests checking compatible releases with the available `azami --version` command

## ADDED Requirements

### Requirement: Explain handshake incompatibility using received compatibility data

The CLI SHALL preserve the failure code, exit status, retry safety, and JSON fields when reporting an incompatible handshake. Received compatibility information SHALL NOT grant authority. The terminal diagnostic SHALL support English and Japanese.

#### Scenario: Valid wire ranges are disjoint

- **WHEN** the CLI or Worker receives a Server wire range that does not overlap the local wire range
- **AND** both ranges are valid
- **THEN** the diagnostic identifies the component whose maximum wire version is below the other's minimum and shows both ranges
- **AND** it suggests running `azami --version` for that component

#### Scenario: A negotiated Server omits a required capability

- **WHEN** the wire version is negotiated but the Server does not advertise a capability required for the operation
- **THEN** the diagnostic names the missing capability without inferring that either component is older
- **AND** it suggests running `azami --version` for the Server

#### Scenario: The handshake cannot establish the older component

- **WHEN** the handshake is incompatible and its available data does not establish which side is older or identify a missing capability
- **THEN** the diagnostic says the older side cannot be identified and shows the available wire ranges
- **AND** it suggests checking both installations with `azami --version`
