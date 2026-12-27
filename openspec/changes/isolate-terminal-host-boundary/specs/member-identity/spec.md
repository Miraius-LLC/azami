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

## ADDED Requirements

### Requirement: Resolve one current target for a local conversation

The Worker SHALL resolve the current target from verified local
foreground evidence. The CLI and terminal picker SHALL use that
resolution for the same conversation. A terminal adapter supplies a
target and a display label as observations.

#### Scenario: An adapter discovers an existing native terminal

- **WHEN** native and adapter observations identify the same foreground process generation and conversation
- **THEN** the Worker preserves the target and window ID it first adopted and publishes the matching adapter label and reported activity
- **AND** an activity-only update preserves the binding revision
- **AND** if the matching adapter observation is lost, the independently observed native target retains its identity and its activity is unknown
- **AND** the CLI, picker, and observed-target list refer to the same target regardless of which source the Worker observed first

#### Scenario: Observations disagree about the foreground conversation

- **WHEN** the native and adapter evidence identify different conversations
- **THEN** the Worker returns no correspondence for that adapter target
- **AND** the adopted native target does not carry activity from the other conversation
- **AND** the picker admits no binding from that correspondence

#### Scenario: A picker cannot verify its source window

- **WHEN** current observations cannot verify the picker source
- **THEN** the picker identifies the unavailable window observation
- **AND** a deadline on a concurrent read does not replace that reason

#### Scenario: A command arrives before the replacement Worker has a correspondence

- **WHEN** the Worker has reconnected and the invoking adapter window is still unverified
- **THEN** the CLI reports an unavailable observation
- **AND** the recorded seat keeps its existing address
- **AND** the same invocation can use that seat after the correspondence is confirmed

#### Scenario: A visible window has not started a conversation

- **WHEN** an agent window appears without a verified conversation
- **THEN** the terminal picker shows it with guidance to send the first message
- **AND** the window and the target list report that it is waiting for a conversation
- **AND** the seating operation refuses to reserve it
- **AND** the open picker makes the same window selectable once the Worker publishes a verified conversation

#### Scenario: A verified conversation changes after selection

- **WHEN** the Worker publishes a different conversation or window before the reviewed seating commits
- **THEN** the existing seating authority rejects the reviewed binding
- **AND** the seating and its notices are left unrecorded
