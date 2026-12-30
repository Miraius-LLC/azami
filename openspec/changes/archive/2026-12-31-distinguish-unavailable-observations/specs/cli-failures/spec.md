## ADDED Requirements

### Requirement: Distinguish enrollment administrator contention from unsafe permissions

The Server SHALL report lock contention separately from an unsafe enrollment administration directory. A competing startup SHALL preserve the active administrator socket.

#### Scenario: The existing administrator holds a valid lock

- **WHEN** a second administrator attempts to start in the same safe directory
- **THEN** it reports the running administrator without suggesting a permission change
