# formation-command-entry Specification

## Purpose

Define the verified command entry used by seated Members and the diagnostics that let callers recover Task operations.

## Requirements

### Requirement: Explain missing Tasks and uncertain creation

A full Task ID that is absent from a verified coordinator's selected Team
SHALL produce Task not found using the same verified Ledger snapshot.
An unverified seat or unresolved short reference SHALL retain its existing
diagnostic and SHALL disclose no additional information about a Task.

#### Scenario: Missing full ID in the coordinator's Team

- **WHEN** a verified coordinator reads a full Task ID missing from the selected Team
- **THEN** the CLI returns `task_not_found` without indicating whether the ID exists in another Team

#### Scenario: The caller lacks authority to read the requested Task

- **WHEN** an explicit Task report read returns an actor-authorization refusal
- **THEN** the CLI preserves `team_actor_required` without disclosing whether the Task exists
- **AND** it shows a first-page command for the Task assignee or Team coordinator to run from their authorized seat

#### Scenario: Uncertain Task create without a known Team

- **WHEN** Task creation cannot establish its outcome
- **THEN** the CLI offers a read-only lookup with the original Command ID and without creation inputs
- **AND** an unknown outcome remains unknown and retry safety remains false

#### Scenario: Look up a Task by its original Command ID

- **WHEN** the original authorized caller runs Task create with a Command ID and no creation inputs
- **THEN** Azami returns the recorded Task for that Command ID if it can verify the caller and scope
- **AND** the lookup never creates a Task or reoffers a Delivery
- **AND** a supplied Team selector narrows the lookup and does not change it into a write

#### Scenario: Repeat the complete Task creation inputs

- **WHEN** an authorized caller supplies the recipient, summary and acceptance criteria with a Command ID
- **THEN** Azami uses the same write path whether the Team is explicit or resolved from the caller's seat
- **AND** a repeated write requires the original actor and intent to return the original Task
- **AND** supplying only part of the creation inputs fails before any write

#### Scenario: Inspect Task create help

- **WHEN** a caller requests `azami task create --help`
- **THEN** the Command ID option explains the read-only form without creation inputs

### Requirement: Retire standalone seated command paths

The Server SHALL accept seated pane listing, Task closure and cancellation, and Team rename and closure through shared Formation entry. It SHALL leave standalone cancellation, rename, and Team closure available to the Operator.

#### Scenario: CLI using shared entry

- **WHEN** a current or preceding CLI prepares and executes one of the five seated operations
- **THEN** the Server applies the existing shared-entry authorization and behavior

#### Scenario: Retired standalone paths

- **WHEN** an authenticated caller submits a standalone pane list or Task closure RPC while the Server admits API requests
- **THEN** the Server returns Connect `unimplemented` (HTTP 501) without changing the ledger

#### Scenario: Standalone Operator paths

- **WHEN** a Member uses standalone cancellation, rename, or Team closure
- **THEN** the Server refuses the request without changing the ledger

### Requirement: Run the seated CLI in a verified Windows conversation

The Windows CLI SHALL verify a process-owned conversation through the local
Worker and use the shared Formation entry for supported seated operations.

#### Scenario: Complete seated work on Windows

- **WHEN** verified Windows callers submit a Task Result, close the Task, and close the Team from their authorized seats
- **THEN** the CLI prepares and executes each permitted operation with the calling conversation's placement
- **AND** an unverified caller cannot execute a seated command

#### Scenario: Operation needs a platform-specific runtime

- **WHEN** an operation requires a runtime that is unavailable on Windows
- **THEN** the CLI identifies the unavailable operation

#### Scenario: Continue a Task wait on Windows

- **WHEN** a verified Windows caller continues a wait using a returned cursor
- **THEN** the CLI uses the same verified report reader and the explicit cursor
- **AND** local automatic checkpoint storage remains Unix-only

### Requirement: Resolve exact Task recipients

Task creation SHALL use the Message Member selector syntax.

#### Scenario: Select an exact Member for a Task

- **WHEN** a coordinator creates a Task for `id=MEMBER_ID`
- **THEN** only the Member with that exact ID in the selected Team can receive the Task
- **AND** reconciliation of a recorded create resolves the selector against the original seating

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

### Requirement: Use the current seated entry for Task and Team operations

Supported seated Task and Team commands SHALL use the shared entry for
read, write, and wait. A refused preparation SHALL prevent mutation
dispatch. Missing shared capability or required overview evidence SHALL
return typed incompatibility. Report input SHALL be consumed at most
once. Recipient-only views SHALL keep their limited scope.

#### Scenario: A current seated peer cannot provide the prepared operation

- **WHEN** the Server cannot prepare a supported seated command or omits its required overview
- **THEN** the CLI SHALL explain the incompatibility without executing a different operation

### Requirement: Verify caller continuity through Formation entry

Azami SHALL identify a seated caller by the verified conversation and its Ledger placement. A seating change SHALL confirm at execution that the caller's window, launch, conversation, and Worker generation match the evidence from Prepare. Delivery capability changes SHALL NOT invalidate the caller's identity. Recoverable Message and Task operations SHALL allow the same caller and placement to complete across a Worker reconnect.

#### Scenario: Only the caller's Message delivery capability changes

- **WHEN** an authorized Member prepares a seating change and only the caller's delivery capability changes before execution
- **THEN** the seating change executes under the same caller and placement

#### Scenario: The caller returns to the same conversation after a Worker reconnect

- **WHEN** the Worker reconnects between Prepare and Execute for a recoverable Message or Task operation and the caller returns to the same conversation
- **THEN** the operation can complete with the original placement and authority

#### Scenario: The window now hosts a different conversation

- **WHEN** a current observation identifies a different conversation in the caller's window before execution
- **THEN** the prepared authority cannot be used to execute the operation
