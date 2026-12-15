# message-delivery Specification

## Purpose

Define the evidence recorded when native route selection prevents input from reaching a verified destination.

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

#### Scenario: Foreground changes while checking recovery

- **WHEN** a read-only recovery check cannot verify the route because the foreground process changed during observation
- **THEN** the Delivery remains eligible for a later check of the original destination
- **AND** a verified change of the target pane, binding, or native session still blocks recovery
- **AND** the check obtains no input admission and submits no input
