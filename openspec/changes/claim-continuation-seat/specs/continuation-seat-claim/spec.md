# Spec Delta

## Purpose

Allow one verified Claude continuation to claim the same occupied seat
after a managed provider designates that continuation.

## ADDED Requirements

### Requirement: Require a nominated and verified successor

A claim SHALL require an enrolled Worker, a current source placement,
and a single-use nomination identifying one live successor on the same
Node. The Worker SHALL verify the caller, OS user, launch generation,
session marker, registration, native socket peer and source lineage.
The nomination SHALL authorize only the exact transfer.

#### Scenario: The nominated background fork claims

- **WHEN** a verified B outside A's launcher tree submits the claim for its exact live nomination
- **THEN** the Server restores the same Member and Role in B even if A is still running
- **AND** B receives native input only after the existing admission checks pass

#### Scenario: Two forks or an ordinary resume claim

- **WHEN** fork startup events or Bash claims lack an exact nomination, report conflicting nominations, or identify a same-UUID resume
- **THEN** the Server refuses to transfer the placement

### Requirement: Fence retirement and reconcile without another write

The shared writer SHALL commit placement and old-dispatch retirement
atomically, with a final check of the nomination and replacement
observation. Lookup by original Command ID and exact intent SHALL
return the durable outcome without performing another transfer.

#### Scenario: Target changes or the Worker restarts

- **WHEN** the successor changes before final verification or its Worker generation no longer owns the grant
- **THEN** the Server refuses the stale claim
- **AND** old credentials or reservations cannot revive a previously retired placement

#### Scenario: The transfer response is lost

- **WHEN** the verified successor reconciles the original Command ID and intent
- **THEN** the response contains the saved outcome if it exists
- **AND** lookup creates no new placement or Delivery

### Requirement: Restrict successors to proven-unsent work

The transfer SHALL retain accepted, unresolved and started attempts
and late Receipts on the original Delivery. It SHALL move only
definitively unsent Task work and current eligible Message notices
without admission, at most once. Notice handoff SHALL preserve the
Message, deadline, slot and retry state.

#### Scenario: Old input admission or transfer wins the writer first

- **WHEN** admission wins first
- **THEN** the accepted attempt stays on its original Delivery
- **AND** when transfer wins first, an old reservation cannot admit input and eligible successor work is offered only at the new placement
