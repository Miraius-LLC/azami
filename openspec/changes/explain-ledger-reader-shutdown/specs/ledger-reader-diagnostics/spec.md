# Ledger reader diagnostics

## Purpose

Help operators and agents identify a server shutdown caused by Ledger reader renewal failure and verify server and Worker recovery through existing operational surfaces.

## ADDED Requirements

### Requirement: Explain fatal reader renewal failure

The server SHALL emit one structured initiating failure record per fatal renewal failure. It SHALL include the failure category, last observed renewal stage, elapsed renewal time and remaining local budget at the start of the attempt when known. A timeout SHALL preserve uncertainty about the outcome of any unacknowledged COMMIT.

#### Scenario: Renewal expires while waiting for COMMIT

- **WHEN** renewal exhausts the local lease while awaiting its COMMIT
- **THEN** the server reports reader lease expiry and the observed COMMIT wait and stops admission under the existing lease fence
- **AND** the record does not claim the transaction rolled back or the database disk caused the delay

#### Scenario: Slow operation recovers in budget

- **WHEN** a slow renewal completes within the current lease budget
- **THEN** the server continues serving under its renewed lease and emits no fatal renewal record

### Requirement: Preserve the fatal process result

A fatal reader renewal failure SHALL return process exit code 1 and a stable typed diagnostic. Secondary shutdown failures SHALL be recorded separately and SHALL NOT replace the initiating failure. Normal clean shutdown SHALL retain its existing result.

#### Scenario: Reader retirement also fails

- **WHEN** renewal initiates shutdown and retiring the reader subsequently fails
- **THEN** the command returns exit 1 with the original reader diagnostic and records the retirement failure separately

### Requirement: Report current readiness evidence

The existing check-ready command SHALL distinguish reported startup, database probe failure, lease expiry, and draining while the listener can respond. An unreachable listener or legacy generic response SHALL report unavailable or unspecified readiness without inferring a shutdown cause. Success SHALL require the existing valid lease and database probe and refer to this check only.

#### Scenario: Readiness before and after replacement

- **WHEN** the old listener closes and a compatible server later starts on the same endpoint
- **THEN** the closed listener yields a transport failure and the replacement reports ready only after its current lease and database probe are verified
- **AND** a ready result does not attest to Worker reconnection or the health of future database writes

### Requirement: Distinguish Worker process and connection evidence

The existing Worker status output SHALL distinguish local process and provider state from server connection evidence. Where current authenticated connection evidence is unavailable, status SHALL show unknown and point to existing Worker log access. Worker reconnection SHALL be identified by the existing structured recovery event or foreground notice under its existing conditions.

#### Scenario: Running Worker through a server outage

- **WHEN** the Worker stays running while its server is down and later reconnects
- **THEN** a running process alone does not produce connected status
- **AND** the Worker log or foreground notice identifies reconnection independently of server readiness
