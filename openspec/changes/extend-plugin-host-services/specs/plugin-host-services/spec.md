# Plugin Host Services

## Purpose

Define the public Rust contracts through which the Worker observes a host,
submits text to a verified session, and supplies resolved provider settings.

## ADDED Requirements

### Requirement: Worker observation subscription

The public plugin contract SHALL expose a typed initial observation snapshot,
ordered changes, and an explicit loss of continuity. The Worker SHALL publish
its normalized observations to the server. The picker SHALL read the server
projection through the shared client and use its affected binding revisions
when submitting a seating plan.

#### Scenario: The Worker starts observing the host

- **WHEN** the Worker subscribes through the enabled Herdr provider
- **THEN** it receives a snapshot and applies subsequent changes in order before publishing the normalized observations
- **AND** the picker reads the resulting server view through the shared client

#### Scenario: The subscription loses continuity

- **WHEN** the provider detects a gap or loses its connection
- **THEN** it explicitly reports loss of continuity
- **AND** the Worker requires a fresh snapshot before treating the observations as current

#### Scenario: A seating plan references a changed binding

- **WHEN** a confirmed plan carries a binding revision that differs from the current revision in the server projection used by the picker
- **THEN** the command requires refreshed observations and renewed confirmation

### Requirement: Guarded host text submission

The Herdr provider SHALL submit text only when the native host can enforce the
expected session binding at submission, including any submit action. The
submission contract SHALL carry the expected binding and deadline and expose
typed outcomes for confirmed handoff, definitive non-submission, and
uncertainty. Expiry before input SHALL produce definitive non-submission.

#### Scenario: The session changes immediately before submission

- **WHEN** the host compares the live binding at submission and observes a different session
- **THEN** the host sends neither text nor a submit action
- **AND** the provider reports definitive non-submission

#### Scenario: The host cannot enforce the expected binding

- **WHEN** the host lacks a verifiable expected-session precondition for this route
- **THEN** the provider returns an unavailable route before sending input
- **AND** if no eligible route can hand off, the Worker exposes the deferral and notifies the coordinator

#### Scenario: The deadline expires before input

- **WHEN** the submission deadline expires before the host sends any input
- **THEN** the host sends neither text nor a submit action
- **AND** the provider reports definitive non-submission

#### Scenario: The host confirms handoff

- **WHEN** Message Delivery selects an eligible Herdr text route and the host confirms submission to the expected binding within the deadline
- **THEN** the provider reports confirmed handoff with the available evidence

#### Scenario: Submission cannot be confirmed

- **WHEN** a timeout or disconnect occurs after input may have been submitted
- **THEN** the provider reports uncertainty
- **AND** it does not repeat the submission

### Requirement: Worker delivery route eligibility

The Worker SHALL follow the
[Message Delivery route conditions](../../../add-message-delivery/specs/message-delivery/spec.md#requirement-select-a-verified-handoff-route)
for ordered native routes and Herdr text eligibility. A host that supports
guarded submission provides a capability. Message Delivery decides when
that capability is eligible. When no eligible route can hand off, the
Worker SHALL expose the deferral and notify the coordinator.

#### Scenario: Native routes are tried in declared order

- **WHEN** the first declared native route is unavailable and the Worker establishes that it submitted no input
- **THEN** the Worker evaluates the next declared route for the live session

#### Scenario: Deployment policy disables Herdr fallback

- **WHEN** the native routes are exhausted without submission and server deployment policy disables `delivery.allow_herdr`
- **THEN** the Worker does not attempt Herdr and exposes the deferral to the coordinator

### Requirement: Resolved settings at provider activation

The Worker SHALL obtain resolved provider settings from `azami-config` and
supply only the provider's declared non-secret values through the public
plugin contract. Provider services SHALL use the supplied values.

#### Scenario: The Worker activates an enabled provider

- **WHEN** the Worker resolves settings for an enabled provider
- **THEN** it supplies a typed settings view containing the provider's declared non-secret values
- **AND** credentials and configuration layers stay outside the view

### Requirement: Public API compatibility and dependency boundaries

The public Rust host services SHALL be additive to existing hook contracts.
The release compatibility gate SHALL check `azami-plugin` against its
previous release under the workspace's minor-compatibility rule.
Providers SHALL use the public plugin contract as their only workspace
dependency. The bundled Herdr provider SHALL own native Herdr I/O.
Formation domain code SHALL remain independent of plugin services and
terminal integrations.

#### Scenario: An existing hook-only plugin builds with the expanded contract

- **WHEN** an implementation of the existing public hooks is built against the expanded API
- **THEN** it compiles without implementing Worker services or changing its existing hooks

#### Scenario: A proposed release changes the public plugin API

- **WHEN** the release gate compares the API against the preceding release
- **THEN** an incompatible public Rust API change fails the minor-compatibility check
