## ADDED Requirements

### Requirement: Retain the Command ID in an uncertain terminal failure

The CLI SHALL include the known Command ID in double quotes immediately after the
`client_outcome_unknown` code on the first terminal error line. It SHALL use
a brief localized explanation and preserve the recovery commands, process
exit status, retry safety, and JSON report.

#### Scenario: Record only the first line of an uncertain write failure

- **WHEN** the CLI reports an unknown outcome and knows the original Command ID
- **THEN** its first terminal error line includes the code and the original Command ID in double quotes
- **AND** it directs the caller to check the outcome before resending
- **AND** the next commands and JSON fields retain their existing behavior

#### Scenario: Time out before receiving a Message preparation response

- **WHEN** Message preparation times out before the CLI receives a Command ID or submits the Message
- **THEN** the CLI does not display a Command ID
- **AND** it reports that the Message was not sent without changing the exit status or retry safety
