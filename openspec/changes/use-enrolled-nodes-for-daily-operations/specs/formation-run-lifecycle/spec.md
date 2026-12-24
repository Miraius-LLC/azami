## ADDED Requirements

### Requirement: Start and manage Teams without an Operator credential

A verified enrolled window on a supported platform SHALL be able to
create a Team with itself as the initial coordinator and with verified
initial targets from its Node. A seated coordinator SHALL retain the
existing follow-on and management operations under the current seat.
Neither path SHALL authorize changes to other Teams without a verified
seat and role that permit the requested operation.

#### Scenario: Create a first Team after machine approval

- **WHEN** the Worker is registered and the caller's vacant window and initial targets are current on that Node
- **THEN** Team creation succeeds without Operator authority and records durable creator provenance
- **AND** an identical Command ID replay retrieves the original Team without adding seats again

#### Scenario: Create the first Team from a native Windows launch

- **WHEN** an enrolled Windows Worker verifies the invoking CLI and its current vacant foreground Codex launch
- **THEN** the CLI can discover its own exact target and create a Team with that target as coordinator without a Client credential or a terminal label
- **AND** the verified Windows coordinator can use the normal CLI management operations

#### Scenario: Refuse an unrelated Windows caller

- **WHEN** the caller does not belong to the verified launch, the Worker generation or foreground conversation changed, or the proposed coordinator target is not the caller's
- **THEN** first creation records no Team or seats
- **AND** the Member MCP tool channel does not acquire coordinator authority

#### Scenario: Manage the Team from its coordinator seat

- **WHEN** the current coordinator adds, removes, or moves a Member, renames the Team, or closes it
- **THEN** the existing intent, binding, Command ID, and lifecycle checks apply
- **AND** closing with unresolved work remains refused
- **AND** the coordinator can add an eligible seat on a different enrolled Node in one `azami member add` command

#### Scenario: Deny an unseated write to an existing Team

- **WHEN** a verified unseated window attempts to change a Team, including one created by its own Node
- **THEN** the Server refuses the change and records no Team event

#### Scenario: Recover only the original seat

- **WHEN** a reconnect proves continuity for an existing coordinator placement
- **THEN** the current scoped recovery is available without Operator authority
- **AND** presenting a different window on the Node alone does not confer the coordinator role

#### Scenario: Inspect an ended Team from its final coordinator seat

- **WHEN** a caller specifies the immutable Team ID to `team show` from the final coordinator's verified Node and conversation
- **THEN** the response reports the Team as ended even when there are no late Delivery Receipts
- **AND** other placements receive `team_not_found` for the ended Team
- **AND** name lookup, lists, and write authority remain scoped as before

## MODIFIED Requirements

### Requirement: Recover unresolved Delivery input from the coordinator seat

The current coordinator SHALL be able to record an unknown input outcome for a
Delivery in their own Team from a verified seat using
`azami team abandon-input` without `--operator`. The command SHALL require the
explicit immutable Team ID, a full Delivery ID or registered eight-character
Delivery reference, a reason, and a Command ID. An unseated Node read and a
former Operator Client credential SHALL NOT authorize this operation.

#### Scenario: An unresolved input lease and grace period have elapsed

- **WHEN** the current coordinator abandons unresolved admitted input after
  both deadlines expire
- **THEN** the Ledger records the coordinator, reason, and Command ID once
- **AND** the Delivery notice identifies the coordinator as the source
- **AND** a matching retry returns the same Delivery ID without recording
  another event
- **AND** the abandonment neither creates a Receipt nor permits another input attempt

#### Scenario: A caller or Delivery is outside the authorized Team

- **WHEN** a regular Member attempts abandonment, the coordinator's credential
  addresses another Team, or the Delivery reference resolves outside the selected Team
- **THEN** the command is refused without recording an event

#### Scenario: A Delivery cannot be abandoned yet

- **WHEN** the admission is already resolved or the lease and grace period have
  yet to expire
- **THEN** the command is refused without recording another outcome

#### Scenario: Unresolved input prevents a lifecycle transition

- **WHEN** the CLI reports `delivery_input_unresolved`
- **THEN** its guidance directs the coordinator to inspect Receipts and use
  `azami team abandon-input` if the outcome remains unknown after expiry

#### Scenario: A compact hook Receipt and abandonment commit in either order

- **WHEN** the authenticated Worker submits a matching `turn_started` Receipt
  by short reference for the original admission, Bind, and native session
- **THEN** a Receipt committed first prevents later abandonment
- **AND** if abandonment committed first, the Receipt is appended as evidence,
  including after Team end, while abandonment and Team state are preserved
- **AND** replaying either recorded command with its original Command ID
  adds no Event
- **AND** recording the Receipt does not authorize another input attempt
