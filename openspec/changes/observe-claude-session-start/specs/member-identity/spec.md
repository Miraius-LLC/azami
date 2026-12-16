## ADDED Requirements

### Requirement: Observe the current foreground Claude session

Azami SHALL use Claude Code SessionStart notifications to refresh its
local Worker observation. A session learned this way SHALL be used only
when current local evidence identifies it as the session of the exact
foreground Claude process at the target. Worker observations, native
delivery checks and local CLI Member verification SHALL use the same
identity. A verified foreground session SHALL take precedence over an
older pane-provider session ID.

#### Scenario: A foreground fork leaves the pane provider behind

- **WHEN** the pane provider reports session A and the current foreground Claude process is verified as session B
- **THEN** Azami observes B at that target and evaluates delivery and Member verification against B
- **AND** an offer or in-flight operation bound to A cannot continue against B

#### Scenario: A background or stale hook reports another session

- **WHEN** a SessionStart report claims B but B cannot be tied to the current foreground process and its native registration
- **THEN** the report cannot set the observed session to B
- **AND** conflicting or incomplete observation is insufficient to establish a replacement session or loss of the old placement

#### Scenario: A SessionStart event keeps the verified ID

- **WHEN** a SessionStart event is followed by a fresh observation of the same binding
- **THEN** Azami does not publish a binding change solely because the hook ran or its source changed

### Requirement: Keep session observation separate from seat authorization

A SessionStart notification SHALL NOT create or move a seat, grant
Member credentials, or redirect a Delivery. A changed session SHALL use
the existing explicit placement recovery and authorization rules.

#### Scenario: The same foreground process changes its session ID

- **WHEN** the same verified foreground Claude process changes from A to B
- **THEN** Azami can observe B without user action
- **AND** B does not inherit A's seat, credentials or delivery destinations
- **AND** pending work remains subject to the existing placement and delivery recovery rules
