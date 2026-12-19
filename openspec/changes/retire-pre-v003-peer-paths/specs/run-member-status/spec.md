## MODIFIED Requirements

### Requirement: Preserve baseline compatibility

Independent full status SHALL check the existing Handshake for
`formation.run-member-status` and require the response's overview field.
Shared full status SHALL require the overview field through its existing
Prepare/Execute route contract, without an extra Handshake. Recipient-only
reads SHALL validate the recipient field. Operator Team name resolution
SHALL retain its existing name and ID checks. Stored records and base
status fields SHALL retain their meanings.

#### Scenario: An independent full status peer lacks support

- **WHEN** an independent full status read needs the overview and the peer lacks the capability or omits the field
- **THEN** the read returns typed protocol incompatibility without rendering a reduced status as success

#### Scenario: A seated Unix caller reads shared full status

- **WHEN** a current Prepare/Execute route supplies the overview for the selected scope
- **THEN** the read succeeds without requiring the independent capability in Prepare or adding a Handshake
- **AND** a missing overview in Execute returns typed protocol incompatibility

#### Scenario: An Operator resolves a Team name

- **WHEN** the independent lookup only resolves a Team name to its ID
- **THEN** the requested name and returned ID remain subject to the existing checks
- **AND** a missing overview does not prevent a successful lookup

#### Scenario: Current status has limited evidence or visibility

- **WHEN** an authorized current peer serves limited visibility, missing or stale observations, or a closed Team
- **THEN** the reply preserves the existing status distinctions and exposes only the caller's authorized scope

#### Scenario: An authorized read asks only for Message recipients

- **WHEN** a caller uses the recipient-only path
- **THEN** the response contains only the authorized recipient projection
- **AND** absence of a full overview does not prevent that response

#### Scenario: An older client ignores the additive response field

- **WHEN** a permitted client reads base status without interpreting the overview field
- **THEN** the existing base fields and stored records retain their meanings
