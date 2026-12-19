## MODIFIED Requirements

### Requirement: Preserve baseline compatibility

Current full status reads that consume the overview SHALL require
`formation.run-member-status` and the overview field. Base status fields
and stored records SHALL retain their meanings. Recipient-only reads SHALL
use the recipient field and SHALL NOT require a full overview.

#### Scenario: Full status peer support is missing

- **WHEN** a full status read needs the overview and the peer lacks the capability or omits the field
- **THEN** the read returns typed protocol incompatibility without rendering a reduced status as success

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
