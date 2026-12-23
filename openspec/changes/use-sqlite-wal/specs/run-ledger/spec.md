## ADDED Requirements

### Requirement: File-backed SQLite permits writes during Ledger reads

The Server SHALL use private-cache SQLite connections and write-ahead
logging for an admitted file-backed runtime Ledger. It SHALL enable WAL
after Ledger admission and before readiness within the startup deadline.
An admission rejection SHALL leave the database journal mode unchanged.

#### Scenario: A reader keeps a snapshot while a Task is cancelled

- **WHEN** one connection holds a read snapshot of the file-backed Ledger
- **THEN** another connection can commit a Task cancellation while the reader remains open
- **AND** the reader continues to see its original snapshot
- **AND** a new read sees the committed cancellation
