# Worker connection delta

## ADDED Requirements

### Requirement: Authorize replacement of an existing Worker enrollment

Worker join SHALL check for an existing local enrollment before reading
pairing input or attempting enrollment. When found, it SHALL identify the
previous server and, if verified, the Node and the active Teams and their
seat counts on that Node. The inspection SHALL use the existing Worker
credential without opening a connection generation. An unavailable
inspection SHALL be identified as unknown.

#### Scenario: Require explicit replacement

- **GIVEN** the machine has a saved enrollment
- **WHEN** the user requests a join without `--replace`
- **THEN** an interactive terminal displays the impact and asks for explicit confirmation
- **AND** rejection, EOF, JSON mode, or missing terminal input or diagnostics leaves the enrollment and pairing input intact
- **AND** `worker_replacement_required` offers both join and recovery help and includes `previous_enrollments` in JSON with each prior origin, verified Node ID, and Team seat counts, using a null Node ID when verification was unavailable

#### Scenario: Wait for a concurrent local operation

- **WHEN** another local join or recovery holds the enrollment lock
- **THEN** the command returns the retry-safe `worker_enrollment_busy` failure before making enrollment changes

#### Scenario: Continue after explicit approval

- **GIVEN** an existing enrollment
- **WHEN** the user confirms replacement or passes `--replace`
- **THEN** join proceeds through the existing pairing flow and shows how an Operator can revoke the old Node after cleanup
- **AND** join itself does not revoke a Node or change Team seating
- **AND** JSON includes the standard success fields `status`, `node_id`, and `server_url` and adds previous enrollment and cleanup information

#### Scenario: Join for the first time

- **WHEN** there is no existing enrollment
- **THEN** terminal and redirected pairing input retain their existing behavior
- **AND** successful join uses the registration acknowledgment defined by the Worker pairing contract
