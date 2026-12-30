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

- **WHEN** an enrolled Windows Worker verifies the invoking CLI and its current vacant foreground Codex or Claude Code launch
- **THEN** `azami team create NAME` creates one Team and seats that exact conversation as coordinator without a Client credential, Formation file, or terminal label
- **AND** the verified Windows coordinator can use the normal CLI management operations

#### Scenario: Refuse an unrelated Windows caller

- **WHEN** the Node is unenrolled, the caller belongs to another window or launch, the Worker generation or foreground conversation changed, or the proposed coordinator binding is stale or belongs to another conversation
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
