## ADDED Requirements

### Requirement: Continue eligible Task delivery after a coordinator move across Nodes

When an authorized coordinator move to a verified window on another Node
continues an existing Task Delivery, the Server SHALL register the
successor for the destination Node in the same transaction as the move.
The original attempt SHALL retain its recorded destination.

#### Scenario: Input admission has not started

- **GIVEN** a Task has an outstanding fenced offer whose input admission has not started
- **WHEN** the coordinator moves to a verified window on a different Node
- **THEN** the new Node can discover exactly one successor for the same Task using normal Delivery recovery

#### Scenario: A Task was already handed off or cancelled

- **WHEN** the coordinator moves to a verified window on a different Node after the Task was handed off or cancelled
- **THEN** the move creates no successor for that Task
