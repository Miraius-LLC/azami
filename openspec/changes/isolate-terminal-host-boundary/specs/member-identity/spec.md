## MODIFIED Requirements

### Requirement: Guide a missing Member observation

When the CLI cannot verify the current Member observation, it SHALL
explain how to inspect the active Worker and verify the intended
execution target. A selected terminal adapter MAY supply a scoped
recovery hint. A missing observation alone SHALL NOT be reported as
proof of a different terminal session.

#### Scenario: Member observation is missing

- **WHEN** Member verification reports a missing observation
- **THEN** the localized diagnostic directs the user to inspect the current Worker and target
- **AND** the CLI guide explains how to recover without a terminal adapter

#### Scenario: The selected adapter provides recovery details

- **WHEN** an adapter can explain how to verify its selected endpoint
- **THEN** its hint supplements the core diagnostic
- **AND** verification still requires current proof of the actor and placement
