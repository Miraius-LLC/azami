## MODIFIED Requirements

### Requirement: Cancel an open Assignment

The server SHALL allow the authenticated Run Operator or its current coordinator
to cancel an open Assignment with an optional reason. It SHALL record a versioned
cancellation Event with the actor, Assignment, any supplied reason, and command identity. A
canceled Assignment SHALL count as terminal for Run end. Prior Reports and
Delivery evidence SHALL remain readable. The same transaction SHALL register one cancellation notice for the current assignee, independently eligible for Delivery after Task closure.

#### Scenario: Cancel work without a Result Report

- **GIVEN** an open Assignment with no Result Report and no unresolved Delivery input
- **WHEN** the Run Operator or current coordinator cancels it with or without a reason
- **THEN** the server records one cancellation Event
- **AND** later Reports and new work Delivery admissions for the Assignment are rejected; only the causally linked cancellation notice is eligible for new input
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
- **THEN** the latest cancellation and any supplied reason are available regardless of the Assignment recipient
- **WHEN** another Member reads Run status or their inbox
- **THEN** cancellation details are available only for Assignments they own

#### Scenario: Retry a committed cancellation

- **WHEN** the same authorized cancellation command is retried after its response was lost
- **THEN** the server returns the original cancellation and notice identities without registering another notice or resubmitting input
- **AND** a different command against the already closed Task remains rejected

#### Scenario: Commit notice intent without a live Worker

- **WHEN** cancellation succeeds while the recipient Worker is disconnected
- **THEN** cancellation and its notice intent are durable together, with pending or deferred Delivery visible through existing reads
- **AND** cancellation success does not depend on the agent receiving the notice

#### Scenario: Fail the atomic write

- **WHEN** registration of the cancellation notice cannot commit, including incompatible live ledger readers
- **THEN** neither cancellation nor notice is committed
- **AND** the existing Task state and Delivery evidence remain intact

#### Scenario: Preserve the Run end fence

- **WHEN** a Run ends before cancellation notice input has been admitted
- **THEN** no new notice input is admitted after Run end and existing reads retain the reason it was not sent
- **AND** an unresolved notice admission blocks Run end under the existing input lease and abandonment rules
- **AND** late matching Receipts for an already admitted notice remain recordable with their original provenance

## ADDED Requirements

### Requirement: Fence seating against unresolved cancellation notice input

Seating validation SHALL include unresolved cancellation-notice admissions for each withdrawn Member, independently of open Task count. Removal, reseating, and transfer SHALL reject such input under the existing unresolved-input classification. Admission and seating SHALL revalidate atomically against current state; seating that commits first SHALL invalidate unadmitted notices for that recipient without retargeting them.

#### Scenario: Admit cancellation notice before removing or moving its Member

- **GIVEN** the recipient has zero open Tasks and a cancellation notice for closed work
- **WHEN** notice admission commits before a plan to vacate, reseat, or transfer that Member
- **THEN** the seating plan is rejected while that notice input remains unresolved, including a reseat to the same session
- **AND** no part of the seating plan commits and cancellation remains recorded
- **AND** an unrelated Member's plan is not blocked by that notice

#### Scenario: Remove or move the Member before notice admission

- **GIVEN** the recipient has zero open Tasks and its cancellation notice is not admitted, whether reserved or unreserved
- **WHEN** a valid vacate, reseat, or transfer commits before notice admission
- **THEN** subsequent notice reservation, binding, and admission are rejected for the old destination and the notice exposes binding-changed deferral
- **AND** identical Node/pane/session values after reseating or later returning do not revive the old notice
- **AND** the notice is never redirected to a successor

#### Scenario: Resolve the notice input fence

- **WHEN** matching evidence or authorized abandonment under the existing lease and grace rules resolves the notice admission
- **THEN** seating can proceed if its other preconditions hold
- **AND** lease expiry alone does not remove the fence or establish that the agent stopped
