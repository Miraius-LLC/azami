## ADDED Requirements

### Requirement: Keep Antigravity manual work independent of automatic Delivery

The Worker SHALL treat a verified Antigravity CLI binding as a manual-only recipient. It SHALL exclude it before Delivery input admission. A manual-only target SHALL NOT change the Node's ability to serve eligible automatic targets.

#### Scenario: Deliver to mixed runtimes on one Node

- **GIVEN** one Worker Node has a manual Antigravity Member and eligible Claude Code and Codex Members
- **WHEN** the coordinator assigns Tasks or sends Messages to those Members
- **THEN** the Antigravity Member can read the recorded work through authorized seated commands and report the result manually
- **AND** the Antigravity automatic handoff issues no input permit, submits no provider input, and records no Delivery Receipt
- **AND** the Claude Code and Codex automatic Deliveries continue through their existing routes

#### Scenario: Reconcile or recover an automatic handoff for a manual target

- **WHEN** a retry, recovery, or hook report refers to an Antigravity automatic handoff
- **THEN** it neither starts native input nor produces a Receipt for that handoff
- **AND** the manual Report remains valid evidence of the work
