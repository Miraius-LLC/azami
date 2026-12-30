# team-close-notices Specification

## Purpose

Record the closure and its notices together so Members can learn that the
Team closed even if their Worker reconnects after the command returns.

## Requirements

### Requirement: Commit Team closure and its notices together

Team closure and its notices SHALL use one Ledger transaction and the current authorized placement. The closure response SHALL be independent of notice receipt.

#### Scenario: Closure is refused or rolled back

- **WHEN** End is refused or its transaction rolls back
- **THEN** no closure notice is registered or offered

#### Scenario: Closure commits before the Worker receives its notice

- **WHEN** End commits for a Team whose recipient has a verified window
- **THEN** the notice is eligible only for that recorded Node, window ID, and conversation, including after the pane number changes or the Worker reconnects
- **AND** a later receipt settles the original notice without changing the closure result
- **AND** the notice's destination gives no authority to the former seat

#### Scenario: Reconnection after reservation or routine cleanup

- **WHEN** the direct offer loses its connection after reservation and before publication, or routine cleanup runs before the first offer
- **THEN** the existing direct Delivery remains eligible for its frozen destination until settled or expired
- **AND** an offer of uncertain input is reconciled without resubmitting its body

#### Scenario: Some closure notices cannot be delivered

- **WHEN** a fresh Team close includes seats without verified windows or notices that could not be stored within the existing capacity
- **THEN** the response distinguishes those seats from seats with notices awaiting delivery
