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

#### Scenario: Give explicit seats without a Formation

- **WHEN** the caller supplies `--seat` without `--formation`
- **THEN** the CLI refuses the invocation and shows `azami member add --help`

#### Scenario: Retry after losing the creation response

- **WHEN** the CLI retries the same intent with the original Command ID
- **THEN** the existing lookup returns the original Team without creating another

#### Scenario: Create from an already seated window

- **WHEN** the verified caller already has a source seat
- **THEN** the existing follow-on authority and Formation checks still apply
