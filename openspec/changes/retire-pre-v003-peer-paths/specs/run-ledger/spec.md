## ADDED Requirements

### Requirement: Accept current supplied seating intent only

When a seating plan carries a supplied intent envelope, the Server SHALL
accept only version 2 for ordinary seating plans. The separate version 3
Role-add envelope and operations without a supplied intent retain their
existing behavior. The Server SHALL refuse unsupported intent or actor
mismatch before a mutation. The Ledger SHALL preserve stored digests
and current same-ID replay.

#### Scenario: Current seating is retried with the same identity

- **WHEN** a permitted caller submits current intent and retries with the same command ID, actor, and intent
- **THEN** the retry returns the recorded result without another Event or duplicate Member

#### Scenario: Supplied intent or authority differs

- **WHEN** the caller supplies version 1, changes the intent for a recorded ID, or presents a different actor
- **THEN** the operation is refused without another Event or duplicate Member
- **AND** the original result remains available to its authorized caller

### Requirement: Preserve current Delivery event gates and records

The Ledger SHALL keep Event Registry and Reader lease checks for
fenced offers and current deferrals. A missing event gate SHALL NOT
cause a lower-fidelity write solely to accommodate an older reader.
Input permission SHALL follow its committed evidence. Records that
existing v0.0.3 Ledgers can contain SHALL remain readable.

#### Scenario: A current Delivery event version cannot be recorded

- **WHEN** a reader prevents activation of the required event kind and version
- **THEN** the Ledger does not record an unfenced substitute or grant input permission
- **AND** existing waiting or reoffer behavior can resume when the version is active

#### Scenario: An existing Ledger is reopened

- **WHEN** a current Server reopens a SQLite or PostgreSQL Ledger containing earlier supported offer records or simple and detailed deferrals
- **THEN** those records remain readable and valid late Receipts can reconcile under the existing rules
