## ADDED Requirements

### Requirement: Distinguish enrolled creation authority from source readiness

A caller at a verified vacant target on an enrolled Node SHALL be able to
create a Team with their current target as coordinator using the enrolled
Worker credential. A missing current source observation after successful
Worker authentication SHALL be distinguishable from a confirmed rejection
of the proposed source or seats.

#### Scenario: A registered Node creates its first Team

- **WHEN** the caller omits `--operator` and a source Team, and the enrolled Worker observes the exact vacant source and proposed coordinator target
- **THEN** creation succeeds with Worker authority and records the Team and its initial seating once
- **AND** repeating the same Command ID and intent returns the original result

#### Scenario: The Worker has yet to publish the source

- **WHEN** enrollment and local caller verification succeed but there is no current Server observation of the source
- **THEN** the CLI reports the missing observation and resolves no seating from it
- **AND** once the same source is current, the same command can proceed through the enrolled Worker route

#### Scenario: The proposed coordinator differs from the verified caller

- **WHEN** the proposed coordinator is another target or conversation
- **THEN** the Server refuses enrolled creation without writing a Team or a seat
