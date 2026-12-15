# message-delivery Specification

## Purpose

Record why a native Delivery did not send input, and preserve input evidence
when an attempt may already have reached its destination.

## Requirements

### Requirement: Record native route selection failures before input

The Worker SHALL record a deferral when a native route probe reaches its
deadline before input admission. It SHALL use the existing deadline
non-submission reason when the Ledger accepts that Event and the existing
observation-unavailable reason when that Event is gated. Recovery checks
SHALL distinguish temporary foreground changes and inconsistent pane
observations from a verified change of destination.

#### Scenario: Route probe expires before input

- **WHEN** a native route probe expires before the Worker requests input admission
- **THEN** the Delivery records the deferral and its deadline reason through existing Delivery reporting
- **AND** the Worker sends no agent input
- **AND** if an older Ledger reader gates the deadline detail, the Delivery records an observation-unavailable deferral

#### Scenario: A macOS foreground reobservation expires

- **WHEN** a transient foreground mismatch prompts another socket observation and that observation times out
- **THEN** the Delivery records the deadline as the deferral cause and the Worker diagnostic retains the earlier foreground evidence

#### Scenario: Foreground changes while checking recovery

- **WHEN** a read-only recovery check cannot verify the route because the foreground process changed during observation
- **THEN** the Delivery remains eligible for a later check of the original destination
- **AND** a verified change of the target pane, binding, or native session still blocks recovery
- **AND** the check obtains no input admission and submits no input

### Requirement: Distinguish pre-write deadlines after admission

The Worker SHALL report a deadline as definitive non-submission when
macOS socket setup or final observation expires after admission and before
any input could have been sent. The report SHALL identify the original
input admission.

#### Scenario: The deadline expires before the macOS socket can receive input

- **WHEN** socket connection, write readiness, or the final socket observation expires before any input can be sent
- **THEN** the Worker reports the existing deadline non-submission reason for the original admission

#### Scenario: The deadline expires after partial socket input

- **WHEN** the deadline expires after the Worker may have sent some input
- **THEN** the Worker leaves the outcome uncertain and reconciles the original attempt without sending again
