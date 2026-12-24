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

## MODIFIED Requirements

### Requirement: Retire standalone seated command paths

The Server SHALL accept seated pane listing, Task creation, reporting, closure
and cancellation, and Team rename and closure through shared Formation entry.
It SHALL remove the retired standalone endpoints for those operations.
The release SHALL use matching Server, Worker, and CLI builds.

#### Scenario: CLI using shared entry

- **WHEN** the CLI prepares and executes one of the seated operations
- **THEN** the Server applies the existing shared-entry authorization and behavior

#### Scenario: Retired standalone paths

- **WHEN** a caller uses the former standalone address for pane listing, Task creation, reporting, closure or cancellation, or Team rename or closure
- **THEN** the address has no registered operation and the Ledger records no effect

#### Scenario: Standalone Operator paths

- **WHEN** the current Server registers Formation routes
- **THEN** its service descriptors and router omit the former standalone Operator writes
- **AND** seated writes continue through shared Formation entry
