## ADDED Requirements

### Requirement: Read optional Formation workflow policy

A version 1 Formation definition MAY declare a `[workflow]` table.
The pure parser SHALL recognize the table and preserve its content and
source positions for host validation. Unknown keys outside the table
SHALL retain their existing rejection behavior. A definition without
the table SHALL supply no Formation workflow overrides.

#### Scenario: Read an existing definition

- **WHEN** a valid version 1 definition omits the workflow table
- **THEN** the parser accepts it and the host uses the other policy layers

### Requirement: Validate Formation workflow policy at the host boundary

The host SHALL use the shared configuration validator for
`[workflow.language]`, `[workflow.guidance]`, `[workflow.shipping]`,
and `[workflow.shipping.checks]`. It SHALL reject
unknown or invalid settings with their Formation file position before
creating the Run. It SHALL reject a nested Formation reference, repository review settings,
a lock declaration, and secret fields.

#### Scenario: Read a Formation-specific shipping policy

- **WHEN** a valid Formation defines `[workflow.shipping]` with `automatic = false`
- **THEN** that setting takes precedence over the repository setting, subject to allowed invocation overrides and the lock for the acting context

#### Scenario: Reject an unknown workflow field

- **WHEN** a Formation definition includes an unsupported key in its workflow table
- **THEN** the host reports its one-based line and column and does not create the Run

## MODIFIED Requirements

### Requirement: Diagnose invalid definitions

The pure parser SHALL reject malformed TOML, unknown keys outside
`[workflow]`, missing required fields, incorrect definition field types,
unsupported versions, duplicate Role IDs, and a coordinator that does not
name a Role. The host SHALL validate the contents of `[workflow]` before
creating a Run. Each rejection SHALL include a human-readable
English message and one-based line and column numbers.

#### Scenario: Repeat a Role ID

- **WHEN** two Role entries specify the same ID
- **THEN** the parser reports the duplicate at the second ID

#### Scenario: Use an unsupported version

- **WHEN** well-formed TOML declares an integer version other than 1
- **THEN** the parser reports that the version is unsupported at its location
  before checking the version 1 fields

#### Scenario: Misspell a key

- **WHEN** a key is unknown at the root or in a Role or Assignment defaults
- **THEN** the parser reports the invalid key with its location

#### Scenario: Omit or mistype a required value

- **WHEN** a required field is missing or a value has the wrong TOML type
- **THEN** the parser reports the field or type error and its source location
