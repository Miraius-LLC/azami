## ADDED Requirements

### Requirement: Cancel an open Assignment

The server SHALL allow the authenticated Run Operator or its current coordinator
to cancel an open Assignment with a nonblank reason. It SHALL record a versioned
cancellation Event with the actor, Assignment, reason, and command identity. A
canceled Assignment SHALL count as terminal for Run end. Prior Reports and
Delivery evidence SHALL remain readable.

#### Scenario: Cancel work without a Result Report

- **GIVEN** an open Assignment with no Result Report and no unresolved Delivery input
- **WHEN** the Run Operator or current coordinator cancels it with a reason
- **THEN** the server records one cancellation Event
- **AND** later Reports and new Delivery admissions for the Assignment are rejected
- **AND** the Run can end when all other end conditions are met

#### Scenario: Keep an unresolved input admission fenced

- **GIVEN** the Assignment has an unresolved Delivery input admission
- **WHEN** an authorized actor attempts cancellation
- **THEN** the server rejects the command and identifies the unresolved Delivery
- **AND** the Operator can use the existing abandonment operation after the lease and grace period expire
- **AND** successful cancellation preserves the recorded Delivery evidence

#### Scenario: Reject unauthorized cancellation

- **WHEN** a Member outside the current coordinator seat attempts cancellation
- **THEN** the server rejects the operation without appending an Event

#### Scenario: Gate replay compatibility

- **GIVEN** a live ledger reader cannot read the cancellation Event version
- **WHEN** a client requests cancellation
- **THEN** the server rejects the new Event until the ledger registry permits its version

#### Scenario: Expose cancellation only to its authorized readers

- **WHEN** the Operator or current coordinator reads Run status
- **THEN** the latest cancellation and its reason are available regardless of the Assignment recipient
- **WHEN** another Member reads Run status or their inbox
- **THEN** cancellation details are available only for Assignments they own
