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

### Requirement: Replay the records produced on a fresh release Ledger

A Server using the v0.0.3 baseline SHALL replay the Report, seating,
and Task history written by the first fresh-Ledger deployment. It SHALL
reject standalone Report version 1 envelopes, unnamed Team starts,
actorless seat records, standalone Task acknowledgement, and standalone
Task handover during ledger replay. Earlier Ledgers remain readable
using the build that wrote them.

#### Scenario: First-deployment records are reopened

- **WHEN** the current build reads a populated baseline Ledger written by the first fresh-Ledger build on either backend
- **THEN** it becomes Ready against the original activation metadata and preserves Report version 2 facts and retained bodies, seating with and without supplied intent, Role-add records, and current attributed Member handover
- **AND** enrolled creation and the continuation rebind retain their placements and recorded outcomes
- **AND** rereading those records does not change their Events or command ranges

#### Scenario: A retired record is encountered

- **WHEN** a baseline ledger read reaches one of the retired record shapes
- **THEN** replay returns a typed ledger error without changing the stored rows

### Requirement: Preserve first-deployment reader admission

The candidate Server SHALL continue to admit a reader against every
activation pair the first fresh-Ledger build can persist. Reader
admission SHALL remain independent of rejection of retired Event rows.

#### Scenario: First-deployment activation has no corresponding Event

- **WHEN** the first fresh-Ledger Server activates a pair and stops without writing that Event
- **THEN** the candidate Server becomes Ready on the same Ledger without deleting activation metadata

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
