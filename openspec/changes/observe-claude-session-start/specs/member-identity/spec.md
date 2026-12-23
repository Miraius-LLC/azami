## ADDED Requirements

### Requirement: Observe the current foreground Claude session

Azami SHALL reconcile the current foreground Claude session using the
local process and registration evidence. Reconciliation SHALL cover
Claude windows with a missing provider ID without requiring a lifecycle
notification. The Worker and CLI SHALL use the same checks and prefer
the verified foreground identity over conflicting provider metadata.

#### Scenario: A foreground fork leaves the pane provider behind

- **WHEN** the provider reports A or has no session ID and the foreground Claude process and its current native registration verify B
- **THEN** the Worker publishes B for the picker and the CLI resolves B at that target
- **AND** an operation pinned to A cannot continue against B

#### Scenario: A Claude session start arrives before the pane provider report

- **WHEN** the Worker receives a local Claude session-start hook for a pane
- **THEN** it can check that pane for the expected session for at most one second and wake the existing observation when the session is visible
- **AND** an already observed session requires no targeted read, and duplicate in-flight hints share one check for the same connection generation, target and session
- **AND** observation hints use separate capacity from continuation and reconnect
- **AND** the hook does not replace foreground or seating verification and quiet reconciliation still works without the hook

#### Scenario: An ordinary terminal starts with a different configuration after subscription

- **WHEN** a newly opened foreground Claude reports SessionStart through the local hook and the caller's process generation and registration corroborate its session
- **THEN** the Worker learns that process's configuration and wakes the existing observation
- **AND** the picker exposes it after the existing native socket verification

#### Scenario: The native socket is temporarily unavailable for a matching seat

- **WHEN** the current foreground and registration still identify A at its existing seat and the native socket temporarily becomes unavailable
- **THEN** ordinary reads and writes can still use the matching placement under the existing authorization checks
- **AND** the observation cannot authorize new placement or native input from that evidence alone

#### Scenario: A pane was skipped while the provider changed

- **WHEN** a pane reports a different or missing provider ID and a fresh local check cannot establish its identity
- **THEN** Azami publishes the identity as unknown
- **AND** an earlier picker reference cannot authorize seating

#### Scenario: A socket outage survives a Worker restart

- **WHEN** the first snapshot after restart independently corroborates the same foreground and registered session as the provider
- **THEN** Azami can verify the existing matching seat while withholding fresh seating and input until full evidence is available

#### Scenario: Verification runs out of time after a stable snapshot

- **WHEN** local verification reaches the deadline shared with snapshot collection
- **THEN** the Worker publishes the evidence it obtained and withholds unchecked identities from seating
- **AND** the next refresh starts at the first known pane skipped or interrupted by that deadline
- **AND** if the interrupted pane uses up the next budget as well, the following refresh advances to the next pane

### Requirement: Keep session observation separate from seat authorization

An observation SHALL NOT create or move a seat, grant
Member credentials, or redirect a Delivery. A changed session SHALL
use explicit placement recovery. A notice retains its original
deadline. Input of unknown outcome SHALL NOT be sent again on the
strength of the session observation.

#### Scenario: The same foreground process changes its session ID

- **WHEN** the same verified foreground Claude process changes from A to B
- **THEN** Azami can observe B without user action while the authorized placement remains on A
- **AND** native input still verifies the original Delivery target and session immediately before submission

#### Scenario: The authorized actor restores placement

- **WHEN** the current coordinator restores a Member seat or the owning Operator restores the displaced coordinator seat through the respective recovery flow
- **THEN** any eligible Delivery follows the existing recovery and Receipt rules from that confirmed placement
- **AND** expired notices and Deliveries with unknown input outcomes are not resent

#### Scenario: Observation becomes incomplete after an offer

- **WHEN** the current target temporarily lacks full observation at BeginInput
- **THEN** the Server refuses without committing input admission and the Worker records an observation deferral
- **AND** once matching full observation returns, an eligible Delivery can recover on the same Worker generation

#### Scenario: A Worker enters retirement preparation after an offer

- **WHEN** a matching Task Delivery reaches BeginInput during a retirement pause
- **THEN** the Server refuses without committing input admission and the Worker records a maintenance deferral
- **AND** after the pause is released, eligible Delivery recovery can resume on the same Worker generation

#### Scenario: A bound Message notice receives a reversible refusal

- **WHEN** BeginInput definitively refuses a bound Message notice because its destination observation is incomplete or the Worker is paused for retirement
- **THEN** the Worker can request admission again with the same Bind within the original deadline while its input gate is open
- **AND** a changed destination or an unconfirmed admission does not authorize another attempt
