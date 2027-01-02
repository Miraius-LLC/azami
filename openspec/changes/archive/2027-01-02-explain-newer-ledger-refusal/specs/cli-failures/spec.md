# cli-failures Specification

## ADDED Requirements

### Requirement: Explain a Ledger that a newer Server has used

When Server startup finds an active Event version that it cannot read, the
CLI and the structured Server log SHALL report `ledger_reader_incompatible`,
exit with status 1, and mark the operation as unsafe to retry. The report
SHALL direct the operator to update the Server and state that the Ledger was
not changed. Its next command SHALL be `azami --version`.

#### Scenario: Return to an earlier Server

- **WHEN** an earlier Server starts on a Ledger whose active Event versions include one it cannot read
- **THEN** it exits before serving requests and reports `ledger_reader_incompatible` in the terminal or JSON diagnostic
- **AND** the active Event versions in the Ledger stay the same
