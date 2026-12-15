# member-identity Specification

## Purpose

Describe safe diagnostic guidance for verification of the current Member seat.

## Requirements

### Requirement: Guide a missing Member observation

When the CLI cannot find a verifiable pane and agent session in the
selected observation, it SHALL explain how to compare the Worker socket
with the intended Herdr session. A missing observation alone SHALL NOT
be reported as proof of a different Herdr session.

#### Scenario: Member observation is missing

- **WHEN** Member verification reports a missing observation
- **THEN** the localized diagnostic directs the user to compare the socket shown by `azami worker status` with the intended Herdr session
- **AND** the getting-started guide explains how to proceed if the sockets differ or match
