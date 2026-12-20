## ADDED Requirements

### Requirement: Retire standalone seated command paths

The Server SHALL accept seated pane listing, Task closure and cancellation, and Team rename and closure through shared Formation entry. It SHALL leave standalone cancellation, rename, and Team closure available to the Operator.

#### Scenario: CLI using shared entry

- **WHEN** a current or preceding CLI prepares and executes one of the five seated operations
- **THEN** the Server applies the existing shared-entry authorization and behavior

#### Scenario: Retired standalone paths

- **WHEN** an authenticated caller submits a standalone pane list or Task closure RPC while the Server admits API requests
- **THEN** the Server returns Connect `unimplemented` (HTTP 501) without changing the ledger

#### Scenario: Standalone Operator paths

- **WHEN** a Member uses standalone cancellation, rename, or Team closure
- **THEN** the Server refuses the request without changing the ledger
