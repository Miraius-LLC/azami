## ADDED Requirements

### Requirement: Negotiate current capabilities before native Delivery input

A Server and Worker SHALL establish the capabilities required by the
selected native Delivery route before enabling its subscription or input.
Missing required capability SHALL refuse that native mode with typed
incompatibility. Generation-only and observation-only connections SHALL
retain their existing behavior and SHALL NOT authorize input.

#### Scenario: Either native peer lacks a required capability

- **WHEN** a Worker requests native input but negotiation or Subscribe cannot establish the required offer, admission, fencing, or route-specific recovery capabilities
- **THEN** native Delivery is refused before any input-capable offer, input, or resulting Receipt

#### Scenario: A current connection has no native input route

- **WHEN** a matching Worker runs generation-only, uses a manual seat, lacks a provider, or has no current observation for the destination
- **THEN** the applicable connection, observation, and manual operations remain usable within their existing authority
- **AND** no native input permission is granted for that destination
