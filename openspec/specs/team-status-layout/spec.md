# team-status-layout Specification

## Purpose

Keep current Member seats and unresolved work easy to find in terminal Team
status. Keep settled Delivery Receipts available in detailed views.

## Requirements

### Requirement: Show current seats before Receipt history

Terminal Team status SHALL focus on current Member seats, observations, open Tasks, and unresolved Delivery issues, including deferred deliveries and undelivered cancellation notices. It SHALL distinguish awaiting input confirmation from an unknown input outcome and omit settled Delivery history and closed Task Reports from text. Team status JSON SHALL retain its existing fields and visibility.

#### Scenario: A Team has seats, unresolved issues, and settled Receipts

- **WHEN** an authorized caller views terminal Team status
- **THEN** it displays seats, current observations, open Tasks, and unresolved Delivery attempts using names or existing short references where available
- **AND** settled Receipt history, including a previously deferred attempt that now has a recorded Receipt, and closed Task Reports are omitted from text while remaining available in Team status JSON and detailed views
