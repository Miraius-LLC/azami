## MODIFIED Requirements

### Requirement: Read a versioned Formation definition

The Formation domain SHALL read version 1 definitions from TOML text without I/O.
A definition SHALL include a root integer `version`, a nonblank string `id`,
a string `coordinator` naming a Role, and one or more `[[roles]]` entries with
a nonblank string `id` each. Role IDs SHALL be unique. Each Role defines a
seat for a Member in a Run. The optional root string `shipper` SHALL name
a declared Role.

#### Scenario: Read a valid definition

- **WHEN** TOML text specifies `version = 1`, a Formation ID, unique Roles, and
  a coordinator whose ID matches one of those Roles
- **THEN** the parser returns the definition without seating any Members

#### Scenario: Read a declared shipper Role

- **WHEN** a valid definition supplies a root `shipper` naming a declared Role
- **THEN** the parser returns the Role ID with the definition
- **AND** omission leaves the field unset

### Requirement: Diagnose invalid definitions

The pure parser SHALL reject malformed TOML, unknown keys outside
`[workflow]`, missing required fields, incorrect definition field types,
unsupported versions, duplicate Role IDs, and a coordinator or shipper
that does not name a Role. The host SHALL validate the contents of
`[workflow]` before creating a Run. Each rejection SHALL include a
human-readable English message and one-based line and column numbers.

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

#### Scenario: Reference an unknown shipper Role

- **WHEN** the root `shipper` names a Role absent from the definition
- **THEN** the parser reports the invalid Role reference at its source location

#### Scenario: Validate workflow policy with a declared shipper

- **WHEN** a definition declares a valid `shipper` and a `[workflow]` table
- **THEN** the pure parser preserves the table and its source positions and resolves the shipper Role
- **AND** the host validates policy before creating the Run
