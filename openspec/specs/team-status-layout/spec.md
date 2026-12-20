# team-status-layout Specification

## Purpose

Keep current Member seats easy to find in terminal Team status alongside historical Delivery evidence.

## Requirements

### Requirement: Show current seats before Receipt history

Terminal Team status SHALL display the authorized Member seat overview
before Receipt history. Team status JSON SHALL retain its existing fields.

#### Scenario: A Team has seats and Receipts

- **WHEN** the terminal Team status contains authorized Member seats and Delivery Receipts
- **THEN** the seat overview appears before the first Receipt
- **AND** the Receipts retain their existing order
