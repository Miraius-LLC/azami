## ADDED Requirements

### Requirement: Page owned conversation Task replies within the local limit

An owned conversation Task list SHALL return each visible Task in assignment order using replies that fit the local size limit. Continuation after a shortened reply SHALL use the cursor of the last returned Task.

#### Scenario: A Task page exceeds the local reply limit

- **WHEN** the Server returns more Tasks than fit in one owned conversation Task list reply
- **THEN** the relay returns an ordered prefix with the complete data for each included Task
- **AND** the continuation returns the remaining Tasks without skipping or repeating those already returned

#### Scenario: The first Task cannot fit in the reply

- **WHEN** the first Task alone exceeds the local reply limit
- **THEN** the relay returns the unavailable result on the existing tool connection
