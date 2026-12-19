## ADDED Requirements

### Requirement: Require shared entry for supported seated reads on Unix

The CLI SHALL use the shared entry for seated Task list, Task Report read,
Team show/list, and Member inspection backed by Team status on Unix. The CLI
SHALL report typed protocol incompatibility when the peer cannot serve the shared route.
The CLI SHALL preserve independent Operator and supported non-Unix reads.

#### Scenario: Current peer serves the authorized scope

- **WHEN** a verified seat invokes a covered read against a matching peer
- **THEN** only authorized contexts, Reports, and Team information are returned
- **AND** an explicitly selected seat or Team constrains the result

#### Scenario: The seated peer lacks shared entry

- **WHEN** an affected invocation cannot use shared entry because the peer lacks support
- **THEN** the CLI reports protocol incompatibility without a standalone read or a change of actor
- **AND** existing retired RPCs retain their typed refusal

### Requirement: Require shared entry for supported seated writes on Unix

The CLI SHALL require shared Prepare for seated Task create, Report write,
Task close, Member Task cancel, Team rename, and Team close on Unix. A
Prepare refusal SHALL prevent mutation dispatch. The CLI SHALL consume
Report input at most once and preserve independent Operator and supported
non-Unix writes.

#### Scenario: A write cannot be prepared

- **WHEN** a peer lacks the shared route or Prepare refuses the selected seat or intent
- **THEN** the CLI reports the typed refusal without a shared Execute or a standalone mutation

#### Scenario: The result of a dispatched write could not be determined

- **WHEN** the response to a dispatched write is lost
- **THEN** reconciliation keeps the original command ID, actor, intent, and submitted body
- **AND** retrying from another seat or with a different intent does not append an Event

### Requirement: Require prepared wait for supported seated Task waits on Unix

The CLI SHALL use prepared wait for both specified Task IDs and the all-open
mode on Unix. Missing prepared wait support SHALL be a typed incompatibility.
A reconnect SHALL preserve the original deadline, cursor, and selected scope.
The CLI SHALL recheck authority over the chosen Report before returning its
body.

#### Scenario: An older peer cannot prepare a Task wait

- **WHEN** a peer lacks prepared wait or returns the older unsupported-scope diagnostic for all-open wait
- **THEN** the CLI returns typed incompatibility and does not open a standalone reader or switch wait modes

#### Scenario: A Report is committed during wait recovery

- **WHEN** the connection drops or a commit races a wake while waiting for specified Tasks or all open Tasks
- **THEN** the wait resumes within the original deadline and cursor
- **AND** it returns one eligible Report under the existing mode's rules or gives the existing timeout or interruption result

#### Scenario: The seat or Team changes after Report selection

- **WHEN** the selected Report is no longer authorized before its body is returned
- **THEN** the CLI returns the existing authority failure without printing the body
