## ADDED Requirements

### Requirement: Allow narrow inspection from a verified enrolled window

The Server SHALL allow a currently verified window of an enrolled Node
to list that Node's panes and inspect Teams with immutable creation
provenance for that Node. It SHALL enforce the scope on direct IDs,
names, filters, cursors, and detail reads. This mode SHALL grant only
read access to Team and Member summaries.

#### Scenario: Inspect a Team from an unseated window

- **WHEN** a verified unseated window lists Teams or reads the summary or Members of a Team created by its Node
- **THEN** the CLI returns only the authorized views without a Client credential
- **AND** the pane inventory returns current windows of that Node with their eligibility, and the target inventory returns only eligible windows

#### Scenario: Scope does not follow a name, cursor, or seat

- **WHEN** the caller uses another Node's Team name, immutable ID or page cursor, or only refers to a Team with unverifiable creator provenance
- **THEN** the Server returns no foreign data and performs no mutation

#### Scenario: An exact Team seat still works

- **WHEN** a verified Member selects their own Team for an existing seated operation
- **THEN** the current role and binding remain the source of authorization
- **AND** an unseated read cannot be exchanged for Member, coordinator, enrollment, or Ledger authority

#### Scenario: A preceding Server lacks the Node read

- **WHEN** a new CLI invokes the Node-scoped read against a Server that lacks it
- **THEN** the CLI reports incompatibility without choosing Client credentials

## MODIFIED Requirements

### Requirement: Retire standalone seated command paths

The Server SHALL accept seated pane listing, Task closure and cancellation,
and Team rename and closure through shared Formation entry. It SHALL reject
retired standalone cancellation, rename, and Team closure for remote
callers after the Operator authority cutover.

#### Scenario: CLI using shared entry

- **WHEN** a compatible CLI prepares and executes one of the seated operations
- **THEN** the Server applies the existing shared-entry authorization and behavior

#### Scenario: Retired standalone paths

- **WHEN** a caller submits a standalone pane list or Task closure RPC while the Server admits API requests
- **THEN** the Server returns Connect `unimplemented` (HTTP 501) without changing the Ledger

#### Scenario: Standalone Operator paths

- **WHEN** a Member uses standalone cancellation, rename, or Team closure
- **THEN** the Server refuses the request without changing the Ledger

#### Scenario: Call a retired Operator write

- **WHEN** a prior CLI or direct RPC caller presents a previous Client credential for standalone cancellation, rename, or Team closure
- **THEN** the Server refuses the request without changing the Ledger
