## ADDED Requirements

### Requirement: Create a Team by name from a verified window

The CLI SHALL accept `azami team create NAME` from a verified vacant window on an enrolled Node. The CLI SHALL supply a Formation whose ID is NAME and whose sole Role and coordinator is `lead`, with Member ID `lead`.

#### Scenario: Create without a pane label

- **WHEN** the caller supplies a name without a Formation or seats
- **THEN** the CLI uses the caller's exact verified window and conversation even if the label is absent or shared
- **AND** successful output shows how to add a Role and seat with `member add --new-role`

#### Scenario: Use an explicit Formation without a coordinator seat

- **WHEN** a Formation file is supplied without an explicit coordinator seat
- **THEN** the CLI selects the exact verified caller window for the Formation's coordinator

#### Scenario: Report a creation that used an explicit Formation

- **WHEN** creation with a Formation file succeeds
- **THEN** the CLI reports the created Team without suggesting a Role to create

#### Scenario: Give explicit seats without a Formation

- **WHEN** the caller supplies `--seat` without `--formation`
- **THEN** the CLI refuses the invocation and shows `azami member add --help`

#### Scenario: Retry after losing the creation response

- **WHEN** the CLI retries the same intent with the original Command ID
- **THEN** the existing lookup returns the original Team without creating another

#### Scenario: Create from an already seated window

- **WHEN** the caller gives only a name and seat discovery returns one or more active seats for the verified window
- **THEN** the CLI refuses the invocation and identifies the Teams and Roles in the diagnostic
- **AND** the diagnostic directs the caller to run the same command in a new, unseated window

#### Scenario: Create after the window's only Team has closed

- **WHEN** the caller gives only a name and the verified window has no remaining active seat
- **THEN** the CLI can create a Team and seat that window as its coordinator

#### Scenario: Create an explicit follow-on from an already seated window

- **WHEN** the verified caller has a source seat and specifies the Formation and initial seats
- **THEN** the existing follow-on authority and Formation checks still apply
