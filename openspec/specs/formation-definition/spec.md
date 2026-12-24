# formation-definition Specification

## Purpose

Define the versioned TOML that describes a Formation, its Roles, and Task defaults.

## Requirements

### Requirement: Read a versioned Formation definition

The Formation domain SHALL read version 1 definitions from TOML text without I/O.
A definition SHALL include a root integer `version`, a nonblank string `id`,
a string `coordinator` naming a Role, and one or more `[[roles]]` entries with
a nonblank string `id` each. Role IDs SHALL be unique. Each Role defines a
seat for a Member in a Team.

#### Scenario: Read a valid definition

- **WHEN** TOML text specifies `version = 1`, a Formation ID, unique Roles, and
  a coordinator whose ID matches one of those Roles
- **THEN** the parser returns the definition without seating any Members

### Requirement: Read Task defaults

The parser SHALL accept an optional `[task_defaults]` table containing
`touching` and `acceptance` arrays of strings. Each omitted array SHALL default
to an empty list. Task creation SHALL record only explicitly supplied
criteria, even when the Formation suggests criteria.

#### Scenario: Upgrade a definition from v0.0.2

- **WHEN** a version 1 definition uses `[assignment_defaults]`
- **THEN** the parser rejects the old table at its source location and tells the reader to replace it with `[task_defaults]` while keeping `version = 1`

#### Scenario: Omit the defaults table

- **WHEN** a valid definition omits `[task_defaults]`
- **THEN** the definition has empty touching and acceptance defaults

#### Scenario: No acceptance criteria supplied

- **WHEN** a Task is created without criteria in a Team whose Formation suggests criteria
- **THEN** the Task has no recorded acceptance criteria

### Requirement: Diagnose invalid definitions

The parser SHALL reject malformed TOML, unknown keys, missing required fields,
incorrect types, unsupported versions, duplicate Role IDs, and a coordinator
that does not name a Role. Each rejection SHALL include a human-readable
English message and one-based line and column numbers.

#### Scenario: Repeat a Role ID

- **WHEN** two Role entries specify the same ID
- **THEN** the parser reports the duplicate at the second ID

#### Scenario: Use an unsupported version

- **WHEN** well-formed TOML declares an integer version other than 1
- **THEN** the parser reports that the version is unsupported at its location
  before checking the version 1 fields

#### Scenario: Misspell a key

- **WHEN** a key is unknown at the root or in a Role or Task defaults
- **THEN** the parser reports the invalid key with its location

#### Scenario: Omit or mistype a required value

- **WHEN** a required field is missing or a value has the wrong TOML type
- **THEN** the parser reports the field or type error and its source location
