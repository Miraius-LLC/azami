## ADDED Requirements

### Requirement: Commit Team closure and its notices together

Team closure and its notices SHALL use one Ledger transaction and the current authorized placement. The closure response SHALL be independent of notice receipt.

#### Scenario: Closure is refused or rolled back

- **WHEN** End is refused or its transaction rolls back
- **THEN** no closure notice is registered or offered

#### Scenario: Closure commits before the Worker receives its notice

- **WHEN** End commits for a Team whose recipient has a verified window
- **THEN** the notice is eligible only for that recorded Node, pane, window, and conversation, including after reconnection
- **AND** a later receipt settles the original notice without changing the closure result
- **AND** the notice's destination gives no authority to the former seat
