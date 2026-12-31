# agent-guidance Specification

## Purpose

Help agents unfamiliar with Azami proceed from a delivered Task to a recorded result using concise, localized guidance available in their installed version.

## Requirements

### Requirement: Explain the delivered Task workflow

The Worker SHALL provide localized guidance that identifies the Task
and supplies commands for checking its scope and reporting on stdin.
The commands SHALL use verified seat context or carry the required
Team scope. The original request, trailing Delivery frame and Receipt
evidence rules SHALL be preserved.

#### Scenario: Start from a delivered Task

- **WHEN** a seated agent receives a Task in English or Japanese
- **THEN** its guidance points to the scoped Task list in JSON for acceptance and to the Task write command for an actual Result on stdin
- **AND** progress uses the same Task write command with progress as its kind
- **AND** the agent is told to end its turn when blocked on a reply or signal, or after reporting its Result

#### Scenario: Preserve evidence and request text

- **WHEN** guidance is prepended to a Task delivery
- **THEN** the original request body remains verbatim and the existing trailing frame remains separate
- **AND** reading guidance or submitting a Report does not create or substitute for a Delivery Receipt
- **AND** missing hook evidence remains unconfirmed under existing rules

### Requirement: Bound recurring guidance

The generated Task guidance SHALL contain at most 16 logical lines, including example and blank lines, excluding the original request and delivery frame. It SHALL remain usable without help or the skill guide. Explanatory prose SHALL target at most 120 English words or 300 Japanese characters, excluding IDs and command syntax.

#### Scenario: Repeat guidance without repeating a manual

- **WHEN** a Task is rendered in either supported language
- **THEN** the generated guidance fits the line budget and its prose target is reviewed
- **AND** it does not embed the full agent guide or require an unavailable command
- **AND** arbitrary request length is not truncated to satisfy the guidance budget

### Requirement: Show a version-matched agent help section

Top-level help SHALL end with a localized agent section of at most six logical lines. Detailed help SHALL explain Task scope discovery and safe recovery. The footer SHALL point to the role guides and seat discovery implemented by the same executable.

#### Scenario: Ship help with the skill guide

- **WHEN** a binary provides both the agent help section and `skills read`
- **THEN** its final agent section points to `azami skills read coordinator`, `azami skills read member`, and `azami member show`, while detailed top-level help explains the received-Task workflow
