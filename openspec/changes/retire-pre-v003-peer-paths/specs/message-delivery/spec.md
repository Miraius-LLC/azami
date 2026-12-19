## ADDED Requirements

### Requirement: Fence native Delivery offers and input

Native input SHALL use a fenced offer for the current destination and
connection generation. Input SHALL require a recorded admission for
that offer. Reoffer across generations SHALL preserve the existing
reservation and outcome checks, including protection against repeated
input when an earlier outcome is unknown.

#### Scenario: An offer cannot authorize input

- **WHEN** the Worker receives an unfenced native offer or detects a stale generation or destination
- **THEN** it makes no Bind or BeginDeliveryInput call and does not dispatch to the provider
- **AND** the Ledger records no new admission

#### Scenario: Input admission is not recorded

- **WHEN** an eligible fenced offer cannot obtain committed admission
- **THEN** the Worker does not dispatch to the provider or report a successful handoff

#### Scenario: A new generation recovers an earlier Delivery

- **WHEN** a matching Worker reconnects after a fenced reservation or a possibly accepted input
- **THEN** reoffer and admission use the current generation and reconcile the previous generation's evidence
- **AND** an uncertain outcome does not permit duplicate input
- **AND** a valid late Receipt remains correlated to the original input
- **AND** a closed Task's obsolete reservation does not block manual work or Worker retirement

### Requirement: Preserve current native Delivery outcomes

Native Delivery recovery, cancellation, and payload-size handling SHALL
use the applicable negotiated capabilities and current destination.
A gap in peer support SHALL NOT be reported as an equivalent legacy
success. Deferred work SHALL retain its current reason and legitimate
simple deferrals SHALL remain readable.

#### Scenario: Recovery or cancellation uses current destination evidence

- **WHEN** recovery or a cancellation notice is due
- **THEN** a matching Worker with current destination evidence can receive the eligible offer
- **AND** missing capabilities or ineligible destination evidence do not produce a new reservation or input-capable offer for that route
- **AND** manual continuation and correlation of already accepted input remain available

#### Scenario: Payload exceeds the native route limit

- **WHEN** a matching native route determines that the payload is too large
- **THEN** it records the size-related deferral without input
- **AND** a later eligible offer or manual action follows the existing rules
