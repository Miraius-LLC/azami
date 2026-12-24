## ADDED Requirements

### Requirement: Show when authorized Task input is awaiting confirmation

Task delivery summaries SHALL distinguish admitted input awaiting a Receipt
from an input outcome left unknown by the existing expiry process.

#### Scenario: Input admission precedes the first Receipt

- **WHEN** a Task Delivery has an admission and no Receipt or recorded expiry
- **THEN** the summary shows that input confirmation is pending
- **AND** a current-assignment Report can still explain the unconfirmed input

#### Scenario: The admission expires without confirmation

- **WHEN** the existing expiry process settles the admission without a Receipt
- **THEN** the summary shows an unknown input outcome
