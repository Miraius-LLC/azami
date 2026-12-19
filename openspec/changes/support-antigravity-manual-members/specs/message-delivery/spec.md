## ADDED Requirements

### Requirement: Keep Antigravity manual work independent of automatic Delivery

The Worker SHALL treat a verified Antigravity CLI binding as a manual-only recipient for Task reads and Report writes. Manual Message reads and writes for Antigravity are outside this phase. The Worker SHALL exclude the target before Delivery input admission. A manual-only target SHALL NOT retain shared offer capacity or change the Node's ability to serve eligible automatic targets.

#### Scenario: Deliver to mixed runtimes on one Node

- **GIVEN** one Worker Node has a manual Antigravity Member and eligible Claude Code and Codex Members
- **WHEN** the coordinator assigns Tasks or sends Messages to those Members
- **THEN** the Antigravity Member can read their Tasks through authorized seated commands and report the results manually
- **AND** any Antigravity offer is deferred without issuing an input permit, submitting provider input, recording a Delivery Receipt or retaining shared offer capacity
- **AND** Claude Code and Codex Task and Message Deliveries and their valid Receipts continue through the existing routes

#### Scenario: Reconcile or recover an automatic handoff for a manual target

- **WHEN** retry or recovery handles an Antigravity offer, or the existing Receipt intake receives a hook report targeting Antigravity
- **THEN** the Worker issues no input permit, submits no input, and records no Receipt for that target
- **AND** eligible Claude Code and Codex hook reports on the same Node still record their Receipts
