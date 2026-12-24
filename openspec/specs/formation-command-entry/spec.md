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

- **WHEN** Task creation cannot establish its outcome or Team
- **THEN** the CLI offers `azami task list --all` for inspection
- **AND** the diagnostic explains matching by `command_id` in the JSON list and continuing with a returned page cursor
- **AND** the diagnostic explains that an explicit Command ID without `--team` only reconciles a prior command and creates no Task
- **AND** retry safety remains false

#### Scenario: Inspect Task create help

- **WHEN** a caller requests `azami task create --help`
- **THEN** the Command ID option explains that omitting `--team` only looks up a prior command and creates no Task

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
