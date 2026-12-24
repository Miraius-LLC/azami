## ADDED Requirements

### Requirement: Acknowledge committed closure and seating

The Server SHALL return a committed Team close or seating plan without waiting for direct delivery withdrawal or dispatch.

#### Scenario: An unrelated Node cannot dispatch

- **WHEN** Team closure or a seating plan commits while another Node's delivery gate is held
- **THEN** the reply confirms the Ledger write while cleanup remains pending
- **AND** a subsequent direct claim cannot use a retired placement

#### Scenario: Cleanup encounters a replacement seat in the same window

- **WHEN** a replacement seat has a direct offer by the time deferred withdrawal runs
- **THEN** withdrawal leaves that offer alone
- **AND** an offer issued before the commit may still reach the old window until its withdrawal arrives

#### Scenario: The Server restarts before cleanup

- **WHEN** a Worker subscribes after Server restart
- **THEN** new offers use the committed placement state
