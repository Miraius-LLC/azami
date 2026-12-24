## ADDED Requirements

### Requirement: Resolve convenient write targets through verified entry

The CLI SHALL select Team, Task, and window targets using the existing verified
scope and SHALL keep the resolved identities fixed for the write and its
reconciliation. It SHALL refuse empty or ambiguous selections before mutating
the Ledger.

#### Scenario: Close a named Team

- **WHEN** a seated coordinator runs `team close NAME` and the name resolves to one Team through their verified seat
- **THEN** the CLI closes that Team using its resolved Team ID and the normal closure conditions
- **AND** a missing name or ID, or an ambiguous name, does not close a Team

#### Scenario: Close the only Task ready for closure

- **WHEN** a coordinator runs `task close` with one verified Team and exactly one open Task has a Result from its current assignment
- **THEN** the CLI closes that Task using its resolved Task ID
- **AND** Progress and Results from earlier assignments do not count

#### Scenario: Look up closure with a shorthand and a Command ID

- **WHEN** the coordinator supplies a Command ID with `team close NAME` or with `task close` without a Task ID
- **THEN** the CLI only looks up a matching recorded closure, without choosing a current Team by name or a new Task candidate
- **AND** if no matching closure can be confirmed, it explains how to recover using the original immutable target ID

#### Scenario: More than one Task is ready to close


- **WHEN** multiple open Tasks in the selected Team have a current Result
- **THEN** the CLI shows their IDs, summaries and assignees and does not close a Task

#### Scenario: No Task is ready to close

- **WHEN** the selected Team has no open Task with a current Result
- **THEN** the CLI explains why no Task was closed

#### Scenario: Add a Member to the only eligible window

- **WHEN** a coordinator omits the window for a new or vacant Role and exactly one window can be seated
- **THEN** the addition uses that verified window's identity
- **AND** if several windows can be seated, the CLI shows the candidates and does not add a Member
- **AND** if candidates share a label, the CLI explains how to choose one by giving it a unique label before using `ROLE@LABEL`
