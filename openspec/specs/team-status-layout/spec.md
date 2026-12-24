# team-status-layout Specification

## Purpose

Keep current Member seats and unresolved work easy to find in terminal Team
status. Keep settled Delivery Receipts available in detailed views.

## Requirements

### Requirement: Show current seats before Receipt history

Terminal Team status SHALL focus on current Member seats, observation, open Tasks, and Delivery issues. Team status JSON SHALL retain its existing fields and visibility.

#### Scenario: A Team has seats and Receipts

- **WHEN** an authorized caller views terminal Team status
- **THEN** it displays seats, current observations, and open Tasks using names or existing short references where available
- **AND** settled Receipt history and closed Task Reports are omitted from text and remain available in the authorized detailed views
