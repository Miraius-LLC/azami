## ADDED Requirements

### Requirement: Identify the requester before approving Node registration

The requesting CLI SHALL send the local machine name when it is available
and fits the existing enrollment label constraints. The approval preview
SHALL identify the name as self-reported and unverified and remind the
administrator to approve only a registration they started on the intended
machine.

#### Scenario: Review a named machine

- **WHEN** an administrator previews an enrollment request with a machine name
- **THEN** the preview shows the name as self-reported and unverified alongside the Server origin, expiry, and requested effects
- **AND** the preview asks the administrator to approve only a registration they started on the intended machine

#### Scenario: Review a request without a machine name

- **WHEN** the requesting CLI cannot supply a machine name
- **THEN** the preview indicates the name is unavailable and the registration can proceed with the existing approval checks

### Requirement: Approve a reviewed registration with its code

The requester SHALL show one approval code. After the preview, `y` or `Y` SHALL
approve the request and any other input SHALL leave it unapproved. The code
SHALL keep its expiry, single use, and failed-attempt limits.

#### Scenario: Approve a reviewed request

- **WHEN** the administrator enters the code, reviews the preview, and types `y` or `Y`
- **THEN** the Server approves that request in one step

#### Scenario: Decline a reviewed request

- **WHEN** the administrator enters anything other than `y` or `Y` after the preview
- **THEN** the request stays unapproved
