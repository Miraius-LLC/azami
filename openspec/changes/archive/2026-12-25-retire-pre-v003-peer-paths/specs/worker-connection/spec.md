## ADDED Requirements

### Requirement: Negotiate current capabilities before native Delivery input

The common Subscribe SHALL validate the authenticated Node and current
generation under existing connection rules. Native input SHALL require
the capabilities for its route before reservation or dispatch. Existing
Receipt forwarding, observation, heartbeat, and generation-only
operation SHALL remain available within their current authority.

#### Scenario: Either native peer lacks a required capability

- **WHEN** a native input route lacks negotiated offers, input admission, fenced reoffer, or a capability required for that route
- **THEN** the route returns its typed refusal or reasoned deferral
- **AND** the Server creates no native reservation or input-capable offer for the refused attempt
- **AND** the common subscription stays available to an otherwise eligible connection

#### Scenario: A native route needs to bind a Delivery session

- **WHEN** the route needs Bind and the current generation lacks Delivery Receipt capability
- **THEN** the route is ineligible before reservation or dispatch and the Bind RPC retains its capability check

#### Scenario: A current connection has no native input route

- **WHEN** a Worker runs Windows generation-only, or a Unix Worker has a manual seat, no provider, or no current observation
- **THEN** generation-only still operates without subscribing
- **AND** Unix Subscribe and eligible Receipt forwarding, observation, and heartbeat remain available
- **AND** no native input permission is granted for that destination

#### Scenario: A Receipt-only reconnect forwards a late Receipt

- **WHEN** an authenticated Unix Worker reconnects without native input capability and forwards a valid late Receipt under its original command ID
- **THEN** the Receipt is stored against the original attempt
- **AND** the reconnect creates no new reservation, input-capable offer, or input permission
