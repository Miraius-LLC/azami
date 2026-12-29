# ledger-reader-diagnostics Specification

## Purpose

Help operators and agents identify a server shutdown caused by Ledger reader renewal failure and verify server and Worker recovery through existing operational surfaces.

## Requirements

### Requirement: Explain fatal reader renewal failure

The server SHALL emit one structured initiating failure record per fatal renewal failure. It SHALL include the failure category, last observed renewal stage, elapsed renewal time and remaining local budget at the start of the attempt when known. The wait stage SHALL distinguish COMMIT from ROLLBACK. A timeout SHALL preserve uncertainty about any unacknowledged COMMIT.

#### Scenario: Renewal expires while waiting for COMMIT

- **WHEN** renewal exhausts the local lease while awaiting its COMMIT
- **THEN** the server reports reader lease expiry and the observed COMMIT wait and stops admission under the existing lease fence
- **AND** COMMIT is reported only as the last observed wait of this attempt, without attributing another slow statement or certifying the transaction outcome

#### Scenario: Renewal expires while rolling back a failed update

- **WHEN** the transaction body fails and the local lease expires while awaiting ROLLBACK
- **THEN** the server reports lease expiry at the rollback stage and retains the earlier failure category when available

#### Scenario: Slow operation recovers in budget

- **WHEN** a slow renewal completes within the current lease budget
- **THEN** the server continues serving under its renewed lease and emits no fatal renewal record

### Requirement: Preserve the fatal process result

A fatal reader renewal failure SHALL return process exit code 1 and a stable typed diagnostic. Secondary shutdown failures SHALL be recorded separately and SHALL NOT replace the initiating failure. Normal clean shutdown SHALL retain its existing result.

#### Scenario: Reader retirement also fails

- **WHEN** renewal initiates shutdown and retiring the reader subsequently fails
- **THEN** the command returns exit 1 with the original reader diagnostic and records the retirement failure separately

#### Scenario: PostgreSQL writer remains active during clean shutdown

- **WHEN** the server has drained and PostgreSQL's Ledger writer lock is held
- **THEN** the server commits removal of its own reader registration without waiting for that advisory lock
- **AND** registration or renewal can activate newly supported Event versions under the existing writer lock
- **AND** a failed or unconfirmed removal still reports a shutdown failure under the existing deadline

#### Scenario: Historical container exit cannot be verified

- **WHEN** the event history for the incident's container ID and time window contains no matching die event with an exit code
- **THEN** the operator guidance treats the container exit status as unknown

### Requirement: Report current readiness evidence

The existing check-ready command SHALL distinguish reported startup, database probe failure, lease expiry, and draining while the listener can respond. An unreachable listener or legacy generic response SHALL report unavailable or unspecified readiness without inferring a shutdown cause. Success SHALL require the existing valid lease and database probe and refer to this check only.

#### Scenario: Readiness before and after replacement

- **WHEN** the old listener closes and a compatible server later starts on the same endpoint
- **THEN** the closed listener yields a transport failure and the replacement reports ready only after its current lease and database probe are verified
- **AND** a ready result does not attest to Worker reconnection or the health of future database writes

#### Scenario: Target server overrides the health port

- **WHEN** a container deployment supplies a non-default AZAMI_HEALTH_PORT
- **THEN** the guidance directs the operator to run check-ready in that container with the effective health port and configuration

### Requirement: Distinguish Worker process and connection evidence

The existing Worker status output SHALL distinguish local process and provider state from server connection evidence. Where current authenticated connection evidence is unavailable, status SHALL show unknown and point to existing Worker log access. Worker reconnection SHALL be identified by the existing structured recovery event or foreground notice under its existing conditions.

#### Scenario: Running Worker through a server outage

- **WHEN** the Worker stays running while its server is down and later reconnects
- **THEN** a running process alone does not produce connected status
- **AND** the Worker log or foreground notice identifies reconnection independently of server readiness

### Requirement: Retry known transient renewal acquisition failures

The server SHALL retry an explicitly recognized pool or writer-lock failure
while the last confirmed reader lease is current. Each attempt SHALL remain
bounded by that lease. The deadline SHALL advance only after the existing
successful renewal and commit checks. The server SHALL stop on expiry or on
other renewal failures, including an unacknowledged transaction finish.

#### Scenario: Writer contention clears within the confirmed lease

- **WHEN** renewal fails to acquire the writer with a known transient error
- **AND** the writer becomes available within the confirmed lease
- **THEN** the next successful renewal allows the server to continue serving

#### Scenario: The confirmed lease expires before renewal succeeds

- **WHEN** transient acquisition failures persist until the confirmed lease expires
- **THEN** the server stops under the existing expiry fence and logs the renewal stage and an operator action
