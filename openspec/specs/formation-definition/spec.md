# formation-definition Specification

## Purpose

Define the versioned TOML that describes a Formation, its Roles, and Assignment defaults.

## Requirements

### Requirement: Read a versioned Formation definition

The Formation domain SHALL read version 1 definitions from TOML text without I/O.
A definition SHALL include a root integer `version`, a nonblank string `id`,
a string `coordinator` naming a Role, and one or more `[[roles]]` entries with
a nonblank string `id` each. Role IDs SHALL be unique. Each Role defines a
seat for a Member in a Run.

#### Scenario: Read a valid definition

- **WHEN** TOML text specifies `version = 1`, a Formation ID, unique Roles, and
  a coordinator whose ID matches one of those Roles
- **THEN** the parser returns the definition without seating any Members

### Requirement: Read Assignment defaults

The parser SHALL accept an optional `[assignment_defaults]` table containing
`touching` and `acceptance` arrays of strings. Each omitted array SHALL default
to an empty list. An actual Assignment still requires acceptance criteria.

#### Scenario: Omit the defaults table

- **WHEN** a valid definition omits `[assignment_defaults]`
- **THEN** the definition has empty touching and acceptance defaults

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

- **WHEN** a key is unknown at the root or in a Role or Assignment defaults
- **THEN** the parser reports the invalid key with its location

#### Scenario: Omit or mistype a required value

- **WHEN** a required field is missing or a value has the wrong TOML type
- **THEN** the parser reports the field or type error and its source location
